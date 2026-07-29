use std::collections::HashMap;

use super::VoxelEngineApp;
use crate::automation::machines::{MachineError, MachineKind};
use crate::automation::mechanical::BlockPos;
use crate::blocks::{
    COPPER_CABLE_ID, ELECTRIC_LAMP_ID, MECHANICAL_GENERATOR_ID, WATER_WHEEL_ID, WINDMILL_HUB_ID,
};
use crate::inventory::ItemStack;
use crate::net::{AutomationState, MachineInventoryAction, NetItemStack, NetMessage};

const AUTOMATION_SYNC_INTERVAL: f32 = 0.20;

#[derive(Clone, Debug)]
pub(crate) struct RemoteAutomationState {
    pub(crate) snapshot: AutomationState,
    pub(crate) current_rpm: f32,
}

pub(crate) struct AutomationHud {
    pub(crate) lines: Vec<String>,
    pub(crate) running: bool,
}

impl VoxelEngineApp {
    pub(crate) fn handle_remote_machine_inventory_click(
        &mut self,
        right_click: bool,
        mouse_x: f32,
        mouse_y: f32,
        ui_scale: f32,
        center_x: f32,
        center_y: f32,
    ) -> bool {
        if !self.net.as_ref().is_some_and(|net| !net.is_host) {
            return false;
        }
        let Some(pos) = self.open_machine_pos else {
            return false;
        };
        let slot_size = 28.0 * ui_scale;
        let inside = |x: f32, y: f32| {
            mouse_x >= x && mouse_x <= x + slot_size && mouse_y >= y && mouse_y <= y + slot_size
        };
        let input_x = center_x - 2.5 * slot_size;
        let input_y = center_y - 4.75 * slot_size;
        let output_x = center_x + slot_size;
        let output_y = center_y - 3.75 * slot_size;
        let action = if inside(input_x, input_y) {
            if let Some(mut dragged) = self.inventory.dragged_item {
                let accepted = self.mechanical_machines.get(&pos).is_some_and(|machine| {
                    crate::automation::machines::machine_recipe(machine.kind, dragged.block_id)
                        .is_some()
                });
                if !accepted {
                    return true;
                }
                let count = if right_click { 1 } else { dragged.count };
                let item = NetItemStack {
                    block_id: dragged.block_id,
                    count,
                    data: dragged.data,
                };
                dragged.count -= count;
                self.inventory.dragged_item = (dragged.count > 0).then_some(dragged);
                MachineInventoryAction::DepositInput(item)
            } else {
                MachineInventoryAction::TakeInput {
                    count: if right_click { 1 } else { 128 },
                }
            }
        } else if inside(output_x, output_y) {
            if self.inventory.dragged_item.is_some() {
                return true;
            }
            MachineInventoryAction::TakeOutput {
                count: if right_click { 1 } else { 128 },
            }
        } else if inside(input_x, center_y - 2.75 * slot_size) {
            return true;
        } else {
            return false;
        };
        if let Some(net) = &self.net {
            net.send_all(&NetMessage::MachineInventoryRequest {
                player_id: self.my_net_id,
                x: pos.x,
                y: pos.y,
                z: pos.z,
                action,
            });
        }
        true
    }

    pub(crate) fn apply_machine_inventory_request(
        &mut self,
        player_id: u32,
        pos: BlockPos,
        action: MachineInventoryAction,
    ) {
        let in_range = self.remote_players.get(&player_id).is_some_and(|player| {
            let dx = player.x - (pos.x as f32 + 0.5);
            let dy = player.y - (pos.y as f32 + 0.5);
            let dz = player.z - (pos.z as f32 + 0.5);
            dx * dx + dy * dy + dz * dz <= 64.0
        });
        let block_id = self.get_block_at(pos.x, pos.y, pos.z);
        if !in_range || MachineKind::from_block_id(block_id).is_none() {
            if let MachineInventoryAction::DepositInput(item) = action {
                self.give_remote_machine_item(player_id, item);
            }
            return;
        }

        self.ensure_machine_at(pos, block_id);
        let mut returned = None;
        let mut rejected = None;
        if let Some(machine) = self.mechanical_machines.get_mut(&pos) {
            match action {
                MachineInventoryAction::DepositInput(item) => {
                    let stack_limit = ItemStack::stack_limit(item.block_id).min(128);
                    let compatible = machine.input.map_or(true, |existing| {
                        existing.block_id == item.block_id && existing.data == item.data
                    });
                    let occupied = machine.input.map_or(0, |existing| existing.count);
                    let count = item
                        .count
                        .min(stack_limit.saturating_sub(occupied))
                        .min(128);
                    let accepted = count > 0
                        && compatible
                        && crate::automation::machines::machine_recipe(machine.kind, item.block_id)
                            .is_some();
                    if accepted {
                        if let Some(input) = machine.input.as_mut() {
                            input.count += count;
                        } else {
                            machine.input = Some(ItemStack {
                                block_id: item.block_id,
                                count,
                                data: item.data,
                            });
                        }
                        if count < item.count {
                            rejected = Some(NetItemStack {
                                count: item.count - count,
                                ..item
                            });
                        }
                    } else {
                        rejected = Some(item);
                    }
                }
                MachineInventoryAction::TakeInput { count } => {
                    returned = take_machine_stack(&mut machine.input, count);
                }
                MachineInventoryAction::TakeOutput { count } => {
                    returned = take_machine_stack(&mut machine.output, count);
                }
            }
        }
        if let Some(item) = returned.or(rejected) {
            self.give_remote_machine_item(player_id, item);
        }
    }

    fn give_remote_machine_item(&self, player_id: u32, item: NetItemStack) {
        if item.block_id == 0 || item.count == 0 {
            return;
        }
        if let Some(net) = &self.net {
            net.send_all(&NetMessage::GiveItem {
                target_id: player_id,
                block_id: item.block_id,
                count: item.count,
                data: item.data,
            });
        }
    }

    /// Host-side delta publication. A complete gameplay snapshot is sent only
    /// after a join/world transfer, while ordinary 5 Hz packets contain changed
    /// positions only.
    pub(crate) fn update_automation_network(&mut self, delta_time: f32) {
        if !self.net.as_ref().is_some_and(|net| net.is_host) {
            return;
        }
        self.automation_net_timer -= delta_time.max(0.0);
        let full = self.automation_full_sync_pending && self.coop_send_queue.is_empty();
        if !full && self.automation_net_timer > 0.0 {
            return;
        }
        self.automation_net_timer = AUTOMATION_SYNC_INTERVAL;

        let current_states = self.collect_automation_states();
        let current: HashMap<_, _> = current_states
            .iter()
            .cloned()
            .map(|state| (state_pos(&state), state))
            .collect();
        let states = if full {
            current_states
        } else {
            current
                .iter()
                .filter_map(|(pos, state)| {
                    (self.automation_net_cache.get(pos) != Some(state)).then_some(state.clone())
                })
                .collect()
        };
        self.automation_net_cache = current;
        self.automation_full_sync_pending = false;
        if states.is_empty() {
            return;
        }
        self.automation_net_sequence = self.automation_net_sequence.wrapping_add(1).max(1);
        if let Some(net) = &self.net {
            net.send_all(&NetMessage::AutomationStates {
                sequence: self.automation_net_sequence,
                full,
                states,
            });
        }
    }

    pub(crate) fn apply_automation_states(
        &mut self,
        sequence: u64,
        full: bool,
        states: Vec<AutomationState>,
    ) {
        if self.net.as_ref().is_some_and(|net| net.is_host)
            || sequence <= self.last_automation_sequence
        {
            return;
        }
        self.last_automation_sequence = sequence;
        if full {
            self.remote_automation.clear();
        }

        for snapshot in states {
            let pos = state_pos(&snapshot);
            if self.get_block_at(pos.x, pos.y, pos.z) != snapshot.block_id {
                continue;
            }
            let current_rpm = self
                .remote_automation
                .get(&pos)
                .map_or(0.0, |remote| remote.current_rpm);
            self.remote_automation.insert(
                pos,
                RemoteAutomationState {
                    snapshot: snapshot.clone(),
                    current_rpm,
                },
            );

            if let Some(kind) = MachineKind::from_block_id(snapshot.block_id) {
                self.ensure_machine_at(pos, snapshot.block_id);
                if let Some(machine) = self.mechanical_machines.get_mut(&pos) {
                    machine.kind = kind;
                    machine.input = snapshot.input.map(item_from_net);
                    machine.output = snapshot.output.map(item_from_net);
                    machine.progress = snapshot.progress.clamp(0.0, 1.0);
                    machine.running = snapshot.running;
                    machine.rpm = snapshot.rpm.max(0.0);
                    machine.error = machine_error_from_code(snapshot.error);
                }
            } else if snapshot.block_id == crate::blocks::MECHANICAL_PUMP_ID {
                let pump = self.pump_states.entry(pos).or_default();
                pump.progress = snapshot.progress.clamp(0.0, 1.0);
                pump.running = snapshot.running;
                pump.rpm = snapshot.rpm.max(0.0);
                pump.error = pump_error_from_code(snapshot.error);
            } else if snapshot.block_id == ELECTRIC_LAMP_ID {
                self.apply_remote_lamp_state(pos, snapshot.lamp_lit);
            }
        }
    }

    fn collect_automation_states(&self) -> Vec<AutomationState> {
        let mut states = Vec::new();
        for (pos, node) in self.mechanical_graph.nodes() {
            let block_id = node.kind.block_id();
            let motion = self.mechanical_graph.motion_at(pos);
            let network = self.mechanical_graph.network_at(pos);
            let mut state = AutomationState {
                x: pos.x,
                y: pos.y,
                z: pos.z,
                block_id,
                running: motion.is_some_and(|motion| motion.rpm > 0.01),
                rpm: motion.map_or(0.0, |motion| motion.rpm),
                direction: motion.map_or(0, |motion| motion.direction),
                produced: network.map_or(node.produced, |network| network.produced),
                consumed: network.map_or(node.consumed, |network| network.consumed),
                capacity: network.map_or(node.capacity, |network| network.capacity),
                progress: 0.0,
                error: 0,
                input: None,
                output: None,
                lamp_lit: false,
            };
            if let Some(machine) = self.mechanical_machines.get(&pos) {
                state.running = machine.running;
                state.rpm = machine.rpm;
                state.progress = machine.progress;
                state.error = machine_error_code(machine.error);
                state.input = machine.input.map(item_to_net);
                state.output = machine.output.map(item_to_net);
            } else if let Some(pump) = self.pump_states.get(&pos) {
                state.running = pump.running;
                state.rpm = pump.rpm;
                state.progress = pump.progress;
                state.error = pump_error_code(pump.error);
            } else if block_id == MECHANICAL_GENERATOR_ID {
                state.running = self
                    .electrical_graph
                    .network_at(pos)
                    .is_some_and(|network| network.energized);
                if !state.running && self.electrical_graph.generator_demand(pos) > 0 {
                    state.error = if network.is_some_and(|network| network.overloaded) {
                        5
                    } else {
                        4
                    };
                }
            } else if block_id == WATER_WHEEL_ID && state.produced <= 0.01 {
                state.error = 10;
            } else if block_id == WINDMILL_HUB_ID && state.produced <= 0.01 {
                state.error = 11;
            } else if node.kind == crate::automation::mechanical::MechanicalKind::ConveyorBelt
                && !state.running
            {
                state.error = 4;
            }
            states.push(state);
        }

        states.extend(self.electrical_graph.nodes().filter_map(|(pos, kind)| {
            use crate::automation::electrical::ElectricalNodeKind;
            matches!(kind, ElectricalNodeKind::Cable | ElectricalNodeKind::Lamp).then(|| {
                let network = self.electrical_graph.network_at(pos);
                let energized = network.is_some_and(|network| network.energized);
                let demand = network.map_or(0.0, |network| network.lamps.len() as f32 * 4.0);
                let lamp_lit = kind == ElectricalNodeKind::Lamp
                    && self.get_orient(pos.x, pos.y, pos.z) & 1 == 1;
                AutomationState {
                    x: pos.x,
                    y: pos.y,
                    z: pos.z,
                    block_id: if kind == ElectricalNodeKind::Lamp {
                        ELECTRIC_LAMP_ID
                    } else {
                        COPPER_CABLE_ID
                    },
                    running: energized,
                    rpm: 0.0,
                    direction: 0,
                    produced: if energized { demand } else { 0.0 },
                    consumed: demand,
                    capacity: 32.0,
                    progress: if energized { 1.0 } else { 0.0 },
                    error: if energized { 0 } else { 4 },
                    input: None,
                    output: None,
                    lamp_lit,
                }
            })
        }));
        states.sort_unstable_by_key(state_pos);
        states
    }

    /// Small player-facing status panel for the automation block under the
    /// crosshair. Internal graph identifiers appear only while F3 is enabled.
    pub(crate) fn automation_hud(&self) -> Option<AutomationHud> {
        if self.inventory.is_open {
            return None;
        }
        let pos = self.looked_at_automation_pos(6.0)?;
        let block_id = self.get_block_at(pos.x, pos.y, pos.z);
        let remote_client = self.net.as_ref().is_some_and(|net| !net.is_host);
        let snapshot = if remote_client {
            self.remote_automation.get(&pos)?.snapshot.clone()
        } else {
            self.local_automation_state(pos, block_id)?
        };
        let load_percent = if snapshot.capacity > 0.01 {
            (snapshot.consumed / snapshot.capacity * 100.0).clamp(0.0, 999.0)
        } else {
            0.0
        };
        let mut lines = vec![
            format!(
                "{} — {}",
                crate::blocks::def(block_id).name,
                if snapshot.running {
                    "Çalışıyor"
                } else {
                    "Duruyor"
                }
            ),
            format!(
                "Güç: {:.1} üretilen / {:.1} tüketilen | Ağ yükü: %{:.0}",
                snapshot.produced, snapshot.consumed, load_percent
            ),
        ];
        if snapshot.progress > 0.0
            || MachineKind::from_block_id(block_id).is_some()
            || block_id == crate::blocks::MECHANICAL_PUMP_ID
        {
            lines.push(format!(
                "Dönüş: {:.1} RPM | İşlem: %{:.0}",
                snapshot.rpm,
                snapshot.progress.clamp(0.0, 1.0) * 100.0
            ));
        } else {
            lines.push(format!("Dönüş: {:.1} RPM", snapshot.rpm));
        }
        lines.push(format!(
            "Durum: {}",
            automation_error_message(snapshot.error)
        ));
        if self.show_debug_menu {
            if let Some(network) = self.mechanical_graph.network_at(pos) {
                lines.push(format!(
                    "Ağ #{} | {} düğüm",
                    network.id.0,
                    network.members.len()
                ));
            } else if let Some(network) = self.electrical_graph.network_at(pos) {
                lines.push(format!(
                    "Elektrik ağı #{} | {} düğüm",
                    network.id.0,
                    network.members.len()
                ));
            }
        }
        Some(AutomationHud {
            lines,
            running: snapshot.running,
        })
    }

    fn looked_at_automation_pos(&self, max_distance: f32) -> Option<BlockPos> {
        let camera = self.camera_pos?;
        let front = self.camera_front?;
        let steps = (max_distance.max(0.0) * 12.0) as usize;
        let mut previous = None;
        for step in 1..=steps {
            let distance = step as f32 / 12.0;
            let pos = BlockPos::new(
                (camera.x + front.x * distance).floor() as i32,
                (camera.y + front.y * distance).floor() as i32,
                (camera.z + front.z * distance).floor() as i32,
            );
            if previous == Some(pos) {
                continue;
            }
            previous = Some(pos);
            let block_id = self.get_block_at(pos.x, pos.y, pos.z);
            if block_id == 0 || block_id == 6 || (100..=106).contains(&block_id) {
                continue;
            }
            return (crate::blocks::has_mechanical_node(block_id)
                || crate::blocks::is_electrical_block(block_id))
            .then_some(pos);
        }
        None
    }

    fn local_automation_state(&self, pos: BlockPos, block_id: u32) -> Option<AutomationState> {
        if let Some(node) = self.mechanical_graph.node(pos) {
            let motion = self.mechanical_graph.motion_at(pos);
            let network = self.mechanical_graph.network_at(pos);
            let mut snapshot = AutomationState {
                x: pos.x,
                y: pos.y,
                z: pos.z,
                block_id,
                running: motion.is_some_and(|motion| motion.rpm > 0.01),
                rpm: motion.map_or(0.0, |motion| motion.rpm),
                direction: motion.map_or(0, |motion| motion.direction),
                produced: network.map_or(node.produced, |network| network.produced),
                consumed: network.map_or(node.consumed, |network| network.consumed),
                capacity: network.map_or(node.capacity, |network| network.capacity),
                progress: 0.0,
                error: 0,
                input: None,
                output: None,
                lamp_lit: false,
            };
            if let Some(machine) = self.mechanical_machines.get(&pos) {
                snapshot.running = machine.running;
                snapshot.rpm = machine.rpm;
                snapshot.progress = machine.progress;
                snapshot.error = machine_error_code(machine.error);
            } else if let Some(pump) = self.pump_states.get(&pos) {
                snapshot.running = pump.running;
                snapshot.rpm = pump.rpm;
                snapshot.progress = pump.progress;
                snapshot.error = pump_error_code(pump.error);
            } else if block_id == WATER_WHEEL_ID && snapshot.produced <= 0.01 {
                snapshot.error = 10;
            } else if block_id == WINDMILL_HUB_ID && snapshot.produced <= 0.01 {
                snapshot.error = 11;
            } else if block_id == MECHANICAL_GENERATOR_ID {
                snapshot.running = self
                    .electrical_graph
                    .network_at(pos)
                    .is_some_and(|network| network.energized);
                if !snapshot.running && self.electrical_graph.generator_demand(pos) > 0 {
                    snapshot.error = if network.is_some_and(|network| network.overloaded) {
                        5
                    } else {
                        4
                    };
                }
            } else if node.kind == crate::automation::mechanical::MechanicalKind::ConveyorBelt
                && !snapshot.running
            {
                snapshot.error = 4;
            }
            return Some(snapshot);
        }

        let electrical = self.electrical_graph.network_at(pos)?;
        let running = electrical.energized;
        Some(AutomationState {
            x: pos.x,
            y: pos.y,
            z: pos.z,
            block_id,
            running,
            rpm: 0.0,
            direction: 0,
            produced: if running {
                electrical.lamps.len() as f32 * 4.0
            } else {
                0.0
            },
            consumed: electrical.lamps.len() as f32 * 4.0,
            capacity: 32.0,
            progress: if running { 1.0 } else { 0.0 },
            error: if running { 0 } else { 4 },
            input: None,
            output: None,
            lamp_lit: block_id == ELECTRIC_LAMP_ID && self.get_orient(pos.x, pos.y, pos.z) & 1 == 1,
        })
    }
}

fn state_pos(state: &AutomationState) -> BlockPos {
    BlockPos::new(state.x, state.y, state.z)
}

fn item_to_net(item: ItemStack) -> NetItemStack {
    NetItemStack {
        block_id: item.block_id,
        count: item.count,
        data: item.data,
    }
}

fn item_from_net(item: NetItemStack) -> ItemStack {
    ItemStack {
        block_id: item.block_id,
        count: item.count.min(128),
        data: item.data,
    }
}

fn take_machine_stack(slot: &mut Option<ItemStack>, requested: u32) -> Option<NetItemStack> {
    let item = slot.as_mut()?;
    let count = requested.max(1).min(item.count);
    let result = NetItemStack {
        block_id: item.block_id,
        count,
        data: item.data,
    };
    item.count -= count;
    if item.count == 0 {
        *slot = None;
    }
    Some(result)
}

fn machine_error_code(error: MachineError) -> u8 {
    match error {
        MachineError::None => 0,
        MachineError::NoInput => 1,
        MachineError::UnsupportedInput => 2,
        MachineError::OutputFull => 3,
        MachineError::NoPower => 4,
        MachineError::NetworkOverloaded => 5,
        MachineError::TooSlow => 6,
    }
}

fn machine_error_from_code(code: u8) -> MachineError {
    match code {
        1 => MachineError::NoInput,
        2 => MachineError::UnsupportedInput,
        3 => MachineError::OutputFull,
        4 => MachineError::NoPower,
        5 => MachineError::NetworkOverloaded,
        6 => MachineError::TooSlow,
        _ => MachineError::None,
    }
}

fn pump_error_code(error: super::fluid_automation::PumpError) -> u8 {
    use super::fluid_automation::PumpError;
    match error {
        PumpError::None => 0,
        PumpError::Unpowered => 4,
        PumpError::Overloaded => 5,
        PumpError::NoWater => 7,
        PumpError::NoPipe => 8,
        PumpError::NoOutlet => 9,
    }
}

fn pump_error_from_code(code: u8) -> super::fluid_automation::PumpError {
    use super::fluid_automation::PumpError;
    match code {
        4 => PumpError::Unpowered,
        5 => PumpError::Overloaded,
        7 => PumpError::NoWater,
        8 => PumpError::NoPipe,
        9 => PumpError::NoOutlet,
        _ => PumpError::None,
    }
}

pub(crate) fn automation_error_message(code: u8) -> &'static str {
    match code {
        1 => "Girdi gerekli",
        2 => "Bu malzeme işlenemez",
        3 => "Çıkış dolu",
        4 => "Mekanik güç yok",
        5 => "Ağ aşırı yüklü",
        6 => "Makine çok yavaş dönüyor",
        7 => "Pompa girişinde su yok",
        8 => "Boru bağlantısı yok",
        9 => "Boru çıkışı kapalı",
        10 => "Akan su gerekli",
        11 => "Yeterli rüzgâr yok",
        _ => "Çalışıyor",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_roundtrip_machine_and_pump_states() {
        for error in [
            MachineError::None,
            MachineError::NoInput,
            MachineError::UnsupportedInput,
            MachineError::OutputFull,
            MachineError::NoPower,
            MachineError::NetworkOverloaded,
            MachineError::TooSlow,
        ] {
            assert_eq!(machine_error_from_code(machine_error_code(error)), error);
        }
        for error in [
            super::super::fluid_automation::PumpError::None,
            super::super::fluid_automation::PumpError::NoWater,
            super::super::fluid_automation::PumpError::NoPipe,
            super::super::fluid_automation::PumpError::NoOutlet,
            super::super::fluid_automation::PumpError::Unpowered,
            super::super::fluid_automation::PumpError::Overloaded,
        ] {
            assert_eq!(pump_error_from_code(pump_error_code(error)), error);
        }
    }
}
