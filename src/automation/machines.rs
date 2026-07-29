//! Inventory and processing rules shared by powered mechanical machines.

use crate::blocks::{
    BONE_ID, BONE_MEAL_ID, COAL_DUST_ID, CRUSHED_COPPER_ORE_ID, CRUSHED_IRON_ORE_ID, FLOUR_ID,
    MECHANICAL_CRUSHER_ID, MECHANICAL_SAW_ID,
};
use crate::inventory::ItemStack;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MachineKind {
    Crusher,
    Saw,
}

impl MachineKind {
    pub const fn from_block_id(block_id: u32) -> Option<Self> {
        match block_id {
            MECHANICAL_CRUSHER_ID => Some(Self::Crusher),
            MECHANICAL_SAW_ID => Some(Self::Saw),
            _ => None,
        }
    }

    pub const fn block_id(self) -> u32 {
        match self {
            Self::Crusher => MECHANICAL_CRUSHER_ID,
            Self::Saw => MECHANICAL_SAW_ID,
        }
    }

    pub const fn requested_load(self) -> f32 {
        match self {
            Self::Crusher => 12.0,
            Self::Saw => 10.0,
        }
    }

    pub const fn minimum_rpm(self) -> f32 {
        match self {
            Self::Crusher => 8.0,
            Self::Saw => 6.0,
        }
    }

    const fn ideal_rpm(self) -> f32 {
        match self {
            Self::Crusher => 18.0,
            Self::Saw => 16.0,
        }
    }

    const fn excessive_rpm(self) -> f32 {
        match self {
            Self::Crusher => 36.0,
            Self::Saw => 40.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MachineRecipe {
    pub input_id: u32,
    pub input_count: u32,
    pub output_id: u32,
    pub output_count: u32,
    pub seconds: f32,
}

pub const fn machine_recipe(kind: MachineKind, input_id: u32) -> Option<MachineRecipe> {
    let recipe = match (kind, input_id) {
        (MachineKind::Crusher, 2) => MachineRecipe::new(2, 1, 21, 1, 6.0),
        (MachineKind::Crusher, 56) => MachineRecipe::new(56, 1, CRUSHED_COPPER_ORE_ID, 1, 8.0),
        (MachineKind::Crusher, 57) => MachineRecipe::new(57, 1, CRUSHED_IRON_ORE_ID, 1, 10.0),
        (MachineKind::Crusher, BONE_ID) => MachineRecipe::new(BONE_ID, 1, BONE_MEAL_ID, 3, 4.0),
        (MachineKind::Crusher, 95) => MachineRecipe::new(95, 1, FLOUR_ID, 2, 5.0),
        (MachineKind::Crusher, 55) => MachineRecipe::new(55, 1, COAL_DUST_ID, 2, 5.0),
        (MachineKind::Saw, 4) => MachineRecipe::new(4, 1, 110, 4, 5.0),
        (MachineKind::Saw, 33) => MachineRecipe::new(33, 1, 111, 4, 5.0),
        (MachineKind::Saw, 34) => MachineRecipe::new(34, 1, 112, 4, 5.0),
        (MachineKind::Saw, 35) => MachineRecipe::new(35, 1, 110, 4, 5.0),
        (MachineKind::Saw, 139) => MachineRecipe::new(139, 1, 141, 4, 5.0),
        (MachineKind::Saw, 23 | 24 | 25 | 110 | 111 | 112 | 141) => {
            MachineRecipe::new(input_id, 1, 45, 4, 3.0)
        }
        _ => return None,
    };
    Some(recipe)
}

impl MachineRecipe {
    const fn new(
        input_id: u32,
        input_count: u32,
        output_id: u32,
        output_count: u32,
        seconds: f32,
    ) -> Self {
        Self {
            input_id,
            input_count,
            output_id,
            output_count,
            seconds,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MachineError {
    #[default]
    None,
    NoInput,
    UnsupportedInput,
    OutputFull,
    NoPower,
    NetworkOverloaded,
    TooSlow,
}

impl MachineError {
    pub const fn message(self) -> &'static str {
        match self {
            Self::None => "Çalışıyor",
            Self::NoInput => "Girdi gerekli",
            Self::UnsupportedInput => "Bu malzeme işlenemez",
            Self::OutputFull => "Çıkış dolu",
            Self::NoPower => "Mekanik güç yok",
            Self::NetworkOverloaded => "Ağ aşırı yüklü",
            Self::TooSlow => "Makine çok yavaş dönüyor",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MachineState {
    pub kind: MachineKind,
    pub input: Option<ItemStack>,
    pub output: Option<ItemStack>,
    /// Normalized recipe progress in `0..1`.
    pub progress: f32,
    pub running: bool,
    pub rpm: f32,
    pub error: MachineError,
    pub active_input_id: u32,
    pub hazard_timer: f32,
}

impl MachineState {
    pub const fn new(kind: MachineKind) -> Self {
        Self {
            kind,
            input: None,
            output: None,
            progress: 0.0,
            running: false,
            rpm: 0.0,
            error: MachineError::NoInput,
            active_input_id: 0,
            hazard_timer: 0.0,
        }
    }

    pub fn recipe(self) -> Option<MachineRecipe> {
        self.input
            .and_then(|input| machine_recipe(self.kind, input.block_id))
    }

    pub fn wants_power(self) -> bool {
        let Some(input) = self.input else {
            return false;
        };
        let Some(recipe) = machine_recipe(self.kind, input.block_id) else {
            return false;
        };
        input.count >= recipe.input_count && output_fits(self.output, recipe)
    }

    /// Advances processing with an already resolved mechanical drive.
    pub fn advance(&mut self, rpm: f32, overloaded: bool, delta_time: f32) -> bool {
        let previous = *self;
        self.running = false;
        self.rpm = if rpm.is_finite() { rpm.max(0.0) } else { 0.0 };
        let Some(input) = self.input else {
            self.progress = 0.0;
            self.active_input_id = 0;
            self.error = MachineError::NoInput;
            return *self != previous;
        };
        let Some(recipe) = machine_recipe(self.kind, input.block_id) else {
            self.progress = 0.0;
            self.active_input_id = 0;
            self.error = MachineError::UnsupportedInput;
            return *self != previous;
        };
        if input.count < recipe.input_count {
            self.error = MachineError::NoInput;
            return *self != previous;
        }
        if self.active_input_id != input.block_id {
            self.progress = 0.0;
            self.active_input_id = input.block_id;
        }
        if !output_fits(self.output, recipe) {
            self.error = MachineError::OutputFull;
            return *self != previous;
        }
        if overloaded {
            self.error = MachineError::NetworkOverloaded;
            return *self != previous;
        }
        if self.rpm <= 0.001 {
            self.error = MachineError::NoPower;
            return *self != previous;
        }
        if self.rpm < self.kind.minimum_rpm() {
            self.error = MachineError::TooSlow;
            return *self != previous;
        }

        self.error = MachineError::None;
        self.running = true;
        let mut speed = (self.rpm / self.kind.ideal_rpm()).clamp(0.25, 1.50);
        if self.rpm > self.kind.excessive_rpm() {
            speed *= 0.75;
        }
        let delta_time = if delta_time.is_finite() {
            delta_time.clamp(0.0, 0.25)
        } else {
            0.0
        };
        self.progress += delta_time * speed / recipe.seconds;
        if self.progress >= 1.0 {
            self.progress -= 1.0;
            let mut input = input;
            input.count -= recipe.input_count;
            self.input = (input.count > 0).then_some(input);
            self.output = Some(match self.output {
                Some(mut output) => {
                    output.count += recipe.output_count;
                    output
                }
                None => ItemStack {
                    block_id: recipe.output_id,
                    count: recipe.output_count,
                    data: 0,
                },
            });
            if self.input.map(|item| item.block_id) != Some(self.active_input_id) {
                self.progress = 0.0;
                self.active_input_id = 0;
            }
        }
        *self != previous
    }
}

fn output_fits(output: Option<ItemStack>, recipe: MachineRecipe) -> bool {
    match output {
        None => true,
        Some(output) => {
            output.block_id == recipe.output_id
                && output.data == 0
                && output.count.saturating_add(recipe.output_count)
                    <= ItemStack::stack_limit(output.block_id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crusher_converts_raw_ore_when_powered() {
        let mut machine = MachineState::new(MachineKind::Crusher);
        machine.input = Some(ItemStack {
            block_id: 56,
            count: 1,
            data: 0,
        });
        for _ in 0..160 {
            machine.advance(18.0, false, 0.05);
        }
        assert!(machine.input.is_none());
        assert_eq!(machine.output.unwrap().block_id, CRUSHED_COPPER_ORE_ID);
    }

    #[test]
    fn progress_is_preserved_when_power_is_cut() {
        let mut machine = MachineState::new(MachineKind::Crusher);
        machine.input = Some(ItemStack {
            block_id: 2,
            count: 1,
            data: 0,
        });
        machine.advance(18.0, false, 1.0);
        let progress = machine.progress;
        machine.advance(0.0, false, 1.0);
        assert_eq!(machine.progress, progress);
        assert_eq!(machine.error, MachineError::NoPower);
    }

    #[test]
    fn saw_produces_more_planks_than_manual_crafting() {
        let recipe = machine_recipe(MachineKind::Saw, 4).unwrap();
        assert_eq!(recipe.output_id, 110);
        assert_eq!(recipe.output_count, 4);
    }

    #[test]
    fn incompatible_output_stops_without_consuming_input() {
        let mut machine = MachineState::new(MachineKind::Crusher);
        machine.input = Some(ItemStack {
            block_id: 55,
            count: 1,
            data: 0,
        });
        machine.output = Some(ItemStack {
            block_id: FLOUR_ID,
            count: 1,
            data: 0,
        });
        machine.advance(18.0, false, 10.0);
        assert_eq!(machine.error, MachineError::OutputFull);
        assert_eq!(machine.input.unwrap().count, 1);
        assert_eq!(machine.progress, 0.0);
    }
}
