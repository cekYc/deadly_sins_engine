// Render/oyun dongusu: window_event + device_event — app/mod.rs'ten ayrildi.
use ash::vk;
use cgmath::InnerSpace; // Vektörleri normalize etmek için gerekli
use cgmath::{Matrix4, Vector3};
use std::time::{Duration, Instant}; // Dönüş hızı için zaman tutucu
use winit::event::DeviceEvent; // Saf fare girdisi için!
use winit::keyboard::{KeyCode, PhysicalKey, Key, NamedKey};
use winit::{
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    window::{WindowId, CursorGrabMode},
};

use crate::game_state::{GameState, GameMode};

use crate::vulkan::allocator::ChunkAllocation;
use crate::vulkan::types::{UniformBufferObject, Vertex, TextVertex};
use crate::world::mesh::{ChunkMesh, worker_build_chunk_mesh};
use crate::world::terrain::worker_generate_chunk;

use crate::inventory::ItemStack;

use crate::physics::DroppedItem;

use crate::blocks::{get_block_hardness, get_tool_speed_multiplier};
use super::{VoxelEngineApp, CameraMode};

impl VoxelEngineApp {
    pub(crate) fn run_window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            // 1. Kapatma İsteği
            WindowEvent::CloseRequested => {
                println!("Motor kapatılıyor...");
                event_loop.exit();
            }

            // Pencere Boyutlandırma
            WindowEvent::Resized(_) => {
                self.window_resized = true;
            }

            // 2. Klavye Girdileri (WASD vb.)
            WindowEvent::KeyboardInput {
                event: kb_event, ..
            } => {
                if self.game_state == GameState::WorldCreate
                    || self.game_state == GameState::JoinInput
                    || self.game_state == GameState::NicknameInput
                {
                    if kb_event.state.is_pressed() {
                        if kb_event.logical_key == Key::Named(NamedKey::Backspace) {
                            self.input_buffer.pop();
                        } else if kb_event.logical_key == Key::Named(NamedKey::Escape) {
                            self.game_state = GameState::MainMenu;
                            self.input_buffer.clear();
                        } else if self.game_state == GameState::NicknameInput
                            && kb_event.logical_key == Key::Named(NamedKey::Enter)
                        {
                            // Adı onayla + kaydet (boşsa "Player")
                            let n = self.input_buffer.trim();
                            self.nickname = if n.is_empty() { "Player".to_string() } else { n.to_string() };
                            self.save_nickname();
                            self.game_state = GameState::MainMenu;
                            self.input_buffer.clear();
                        } else if self.game_state == GameState::JoinInput
                            && kb_event.logical_key == Key::Named(NamedKey::Enter)
                        {
                            // Sadece LAN: girilen host'un IP'si (port yazılmadıysa 25565 eklenir).
                            let raw = self.input_buffer.trim().to_string();
                            if !raw.is_empty() {
                                let addr = if raw.contains(':') { raw } else { format!("{}:25565", raw) };
                                self.coop_join(&addr);
                            }
                            // Welcome gelince update_net coop_enter_host_world'ü çağırır.
                        } else if let Key::Character(c) = kb_event.logical_key.as_ref() {
                            let ok = if self.game_state == GameState::JoinInput {
                                // LAN IP: yalnızca rakam, nokta ve iki nokta (port) yazılabilir
                                c.chars().all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ':')
                            } else {
                                c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == ' ' || ch == '_')
                            };
                            // Nickname 16 karakterle sınırlı
                            let cap = if self.game_state == GameState::NicknameInput { 16 } else { 100 };
                            if ok && self.input_buffer.chars().count() < cap {
                                self.input_buffer.push_str(c);
                            }
                        }
                    }
                    return; // Menüde diğer tuşları (WASD vs) işletme
                }

                // Co-op sohbet girişi: Playing'de T ile açılır; açıkken tüm yazıyı yakalar
                if self.game_state == GameState::Playing && self.chat_open {
                    if kb_event.state.is_pressed() {
                        self.chat_idle = 8.0; // tuşa basıldı → oto-kapanma sayacını sıfırla
                        if kb_event.logical_key == Key::Named(NamedKey::Backspace) {
                            self.input_buffer.pop();
                        } else if kb_event.logical_key == Key::Named(NamedKey::Escape) {
                            self.chat_open = false;
                            self.input_buffer.clear();
                        } else if kb_event.logical_key == Key::Named(NamedKey::Enter) {
                            let msg = self.input_buffer.trim().to_string();
                            self.input_buffer.clear();
                            self.chat_open = false;
                            if !msg.is_empty() {
                                self.send_chat(&msg);
                            }
                        } else if let Key::Character(c) = kb_event.logical_key.as_ref() {
                            if self.input_buffer.chars().count() < 100 {
                                self.input_buffer.push_str(c);
                            }
                        }
                    }
                    return; // sohbet açıkken oyun tuşlarına geçme
                }

                if self.game_state != GameState::Playing {
                    return; // Sadece oyundayken tuş girdilerini al
                }

                if let PhysicalKey::Code(keycode) = kb_event.physical_key {
                    if kb_event.state.is_pressed() {
                        self.keys_down.insert(keycode);

                        // F1: 1. şahışta gövdeyi aç/kapat
                        if keycode == KeyCode::F1 && !kb_event.repeat && self.game_state == GameState::Playing {
                            self.camera_mode = match self.camera_mode {
                                CameraMode::FirstPersonBody => CameraMode::FirstPerson,
                                _ => CameraMode::FirstPersonBody, // FirstPerson / ThirdPerson → gövdeli
                            };
                        }
                        // F5: 3. şahıs aç/kapat
                        if keycode == KeyCode::F5 && !kb_event.repeat && self.game_state == GameState::Playing {
                            self.camera_mode = match self.camera_mode {
                                CameraMode::ThirdPerson => CameraMode::FirstPersonBody,
                                _ => CameraMode::ThirdPerson,
                            };
                        }

                        // Sohbet aç (T): yalnızca co-op aktifken ve envanter kapalıyken
                        if keycode == KeyCode::KeyT && !kb_event.repeat
                            && self.game_state == GameState::Playing
                            && self.net.is_some() && !self.inventory.is_open
                        {
                            self.chat_open = true;
                            self.chat_idle = 8.0; // boştaysa 8 sn sonra oto-kapan
                            self.input_buffer.clear();
                            self.keys_down.clear(); // basılı hareket tuşları kaydırmasın
                        }

                        // CO-OP test tuşları (v0.2.1): F9 = host ol, F10 = localhost'a katıl
                        if keycode == KeyCode::F9 && !kb_event.repeat && self.game_state == GameState::Playing {
                            self.coop_host();
                        }
                        // F10: ana menüden de katılınabilir (kendi dünyana girmeden)
                        if keycode == KeyCode::F10 && !kb_event.repeat
                            && (self.game_state == GameState::Playing || self.game_state == GameState::MainMenu)
                        {
                            self.coop_join("127.0.0.1:25565");
                        }

                        if keycode == KeyCode::Escape && !kb_event.repeat {
                            if self.inventory.is_open {
                                self.inventory.is_open = false;
                                self.inventory.return_crafting_to_inventory(); // mat depolama olmasın
                                self.open_chest_pos = None;
                                self.open_furnace_pos = None;
                                self.open_machine_pos = None;
                                self.chest_anim_opening = false; // kapak kapanma animasyonu
                                if let Some(window) = &self.window {
                                    let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                    window.set_cursor_visible(false);
                                }
                            } else if self.game_state == GameState::Playing {
                                self.game_state = GameState::PauseMenu;
                                if let Some(window) = &self.window {
                                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                                    window.set_cursor_visible(true);
                                }
                            } else if self.game_state == GameState::PauseMenu {
                                self.game_state = GameState::Playing;
                                if let Some(window) = &self.window {
                                    let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                    window.set_cursor_visible(false);
                                }
                            }
                            self.keys_down.clear(); // Reset keys
                        }

                        if keycode == KeyCode::KeyV && !kb_event.repeat {
                            if self.game_mode == GameMode::Creative {
                                self.is_noclip = !self.is_noclip;
                                println!("Noclip Modu: {}", if self.is_noclip { "AÇIK" } else { "KAPALI" });
                            }
                        }
                        
                        if keycode == KeyCode::KeyM && !kb_event.repeat {
                            if let Some(audio) = &mut self.audio_engine {
                                audio.toggle_music();
                            }
                        }
                        // Q: seçili hotbar eşyasından bir adet at (oyuncunun baktığı yöne fırlat)
                        if keycode == KeyCode::KeyQ && !kb_event.repeat
                            && self.game_state == GameState::Playing && !self.inventory.is_open
                        {
                            let sel = self.inventory.selected_slot;
                            if let Some(item) = self.inventory.slots[sel] {
                                let block_id = item.block_id;
                                if item.count > 1 {
                                    self.inventory.slots[sel] = Some(ItemStack { block_id, count: item.count - 1, data: item.data });
                                } else {
                                    self.inventory.slots[sel] = None;
                                }
                                if let (Some(cam), Some(front)) = (self.camera_pos, self.camera_front) {
                                    let len = (front.x * front.x + front.y * front.y).sqrt();
                                    let (fx, fy) = if len > 0.001 { (front.x / len, front.y / len) } else { (1.0, 0.0) };
                                    // Doğma noktası katı bir hücreye (kapı/duvar) denk gelirse
                                    // eşyayı oyuncunun bulunduğu hücrede doğur (içine gömülmesin)
                                    let mut sx = cam.x + fx * 0.6;
                                    let mut sy = cam.y + fy * 0.6;
                                    let sz = cam.z - 0.3;
                                    if !self.item_cell_passable(sx.floor() as i32, sy.floor() as i32, (sz + 0.1).floor() as i32) {
                                        sx = cam.x;
                                        sy = cam.y;
                                    }
                                    self.dropped_items.push(DroppedItem {
                                        id: 0,
                                        x: sx,
                                        y: sy,
                                        z: sz,
                                        vx: fx * 7.0,
                                        vy: fy * 7.0,
                                        vz: 2.0,
                                        block_id,
                                        count: 1,
                                        data: item.data, // dayanıklılık atılan eşyada korunur
                                        age: -0.7, // atılan eşya ~0.7sn boyunca toplanamaz (uzağa uçsun)
                                    });
                                }
                            }
                        }
                        if keycode == KeyCode::KeyE && !kb_event.repeat {
                            self.inventory.is_open = !self.inventory.is_open;
                            if !self.inventory.is_open {
                                self.inventory.return_crafting_to_inventory(); // mat depolama olmasın
                            }
                            if let Some(window) = &self.window {
                                if self.inventory.is_open {
                                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                                    window.set_cursor_visible(true);
                                } else {
                                    self.open_chest_pos = None;
                                    self.open_furnace_pos = None;
                                    self.open_machine_pos = None;
                                    self.chest_anim_opening = false; // kapak kapanma animasyonu
                                    let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                    window.set_cursor_visible(false);
                                }
                            }
                        }
                        if keycode == KeyCode::F3 && !kb_event.repeat {
                            self.show_debug_menu = !self.show_debug_menu;
                            if !self.show_debug_menu {
                                println!("\x1B[2J\x1B[1;1H"); // Temizle
                            }
                        }
                    } else {
                        self.keys_down.remove(&keycode);
                    }
                }
            }
            // Farenin sol (Kırma) ve sağ (Koyma) tıkını dinliyoruz.
            WindowEvent::MouseWheel { delta, .. } => {
                if let winit::event::MouseScrollDelta::LineDelta(_x, y) = delta {
                    if y < 0.0 {
                        self.inventory.selected_slot += 1;
                        if self.inventory.selected_slot > 9 {
                            self.inventory.selected_slot = 0;
                        }
                    } else if y > 0.0 {
                        if self.inventory.selected_slot == 0 {
                            self.inventory.selected_slot = 9;
                        } else {
                            self.inventory.selected_slot -= 1;
                        }
                    }

                    let block_name = crate::blocks::def(self.inventory.get_selected_block_id()).name;
                    println!("Seçilen Slot: {} | Blok: {} ({})", self.inventory.selected_slot, block_name, self.inventory.get_selected_block_id());
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                self.mouse_pos = (position.x, position.y);
            }
            
            WindowEvent::MouseInput { state, button, .. } => {
                if self.game_state != GameState::Playing && state.is_pressed() && button == winit::event::MouseButton::Left {
                    let extent = self.swapchain_extent.unwrap();
                    let ui_scale = ((extent.width as f32) / 600.0).floor().max(2.0);
                    let _mx = self.mouse_pos.0 as f32;
                    let my = self.mouse_pos.1 as f32;
                    
                    if self.game_state == GameState::MainMenu {
                        let _cx = extent.width as f32 / 2.0;
                        let cy = extent.height as f32 / 2.0;
                        
                        // btn1: TEK OYUNCULU
                        if my > cy - 30.0 * ui_scale && my < cy {
                            self.load_worlds_list();
                            if self.worlds_list.is_empty() {
                                self.game_state = GameState::WorldCreate;
                            } else {
                                self.game_state = GameState::WorldSelect;
                            }
                        }
                        // btn2: COK OYUNCU (KATIL)
                        else if my > cy + 20.0 * ui_scale && my < cy + 50.0 * ui_scale {
                            self.game_state = GameState::JoinInput;
                            self.input_buffer.clear(); // kod ya da IP yazılacak
                        }
                        // btn3: ISIM (nickname belirle)
                        else if my > cy + 70.0 * ui_scale && my < cy + 100.0 * ui_scale {
                            self.game_state = GameState::NicknameInput;
                            self.input_buffer = self.nickname.clone();
                        }
                        // btn4: CIKIS
                        else if my > cy + 120.0 * ui_scale && my < cy + 150.0 * ui_scale {
                            event_loop.exit();
                        }
                    } else if self.game_state == GameState::WorldSelect {
                        let _cx = extent.width as f32 / 2.0;
                        let mut btn_y = 50.0 * ui_scale + 60.0 * ui_scale;
                        
                        // Select world
                        for i in 0..self.worlds_list.len() {
                            if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                                self.menu_selection = i;
                            }
                            btn_y += 30.0 * ui_scale;
                        }
                        btn_y += 20.0 * ui_scale;
                        
                        if !self.worlds_list.is_empty() {
                            // LOAD
                            if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                                self.world_name = self.worlds_list[self.menu_selection].name.clone();
                                self.game_mode = self.worlds_list[self.menu_selection].mode;
                                self.world_seed = self.worlds_list[self.menu_selection].seed;
                                self.load_world();
                                self.game_state = GameState::Loading;
                                if let Some(window) = &self.window {
                                    let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                    window.set_cursor_visible(false);
                                }
                            }
                            btn_y += 30.0 * ui_scale;
                            // DELETE
                            if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                                let name = self.worlds_list[self.menu_selection].name.clone();
                                let _ = std::fs::remove_file(format!("worlds/{}.meta", name));
                                let _ = std::fs::remove_file(format!("worlds/{}.bin", name));
                                let _ = std::fs::remove_file(format!("worlds/{}.player", name));
                                self.load_worlds_list();
                                if self.worlds_list.is_empty() {
                                    self.game_state = GameState::MainMenu;
                                }
                            }
                            btn_y += 30.0 * ui_scale;
                        } else {
                            btn_y += 40.0 * ui_scale;
                        }
                        btn_y += 20.0 * ui_scale;
                        
                        // NEW WORLD
                        if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                            self.game_state = GameState::WorldCreate;
                            self.input_buffer.clear();
                        }
                        btn_y += 30.0 * ui_scale;
                        
                        // BACK
                        if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                            self.game_state = GameState::MainMenu;
                        }
                    } else if self.game_state == GameState::WorldCreate {
                        let mut cy = 100.0 * ui_scale + 80.0 * ui_scale + 60.0 * ui_scale;
                        
                        // MODE TOGGLE
                        if my > cy - 10.0 * ui_scale && my < cy + 20.0 * ui_scale {
                            if self.game_mode == GameMode::Survival {
                                self.game_mode = GameMode::Creative;
                            } else {
                                self.game_mode = GameMode::Survival;
                            }
                        }
                        cy += 60.0 * ui_scale;
                        
                        // CREATE AND PLAY
                        if my > cy - 10.0 * ui_scale && my < cy + 20.0 * ui_scale {
                            if self.input_buffer.is_empty() {
                                let mut idx = 1;
                                loop {
                                    let candidate = if idx == 1 { "dünyam".to_string() } else { format!("dünyam {}", idx) };
                                    if !std::path::Path::new(&format!("worlds/{}.meta", candidate)).exists() {
                                        self.input_buffer = candidate;
                                        break;
                                    }
                                    idx += 1;
                                }
                            }
                            
                            // Check existing
                            if std::path::Path::new(&format!("worlds/{}.meta", self.input_buffer)).exists() {
                                let mut idx = 1;
                                loop {
                                    let candidate = format!("{} ({})", self.input_buffer, idx);
                                    if !std::path::Path::new(&format!("worlds/{}.meta", candidate)).exists() {
                                        self.input_buffer = candidate;
                                        break;
                                    }
                                    idx += 1;
                                }
                            }
                            
                            self.world_name = self.input_buffer.clone();
                            self.world_seed = 0; // Force generating a new seed
                            self.save_metadata();
                            self.chunk_cache.clear();
                            self.mesh_cache.clear();
                            self.load_world(); // Loads if exists, else starts empty
                            self.game_state = GameState::Loading;
                            if let Some(window) = &self.window {
                                let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                window.set_cursor_visible(false);
                            }
                        }
                        cy += 40.0 * ui_scale;
                        
                        // CANCEL
                        if my > cy - 10.0 * ui_scale && my < cy + 20.0 * ui_scale {
                            if self.worlds_list.is_empty() {
                                self.game_state = GameState::MainMenu;
                            } else {
                                self.game_state = GameState::WorldSelect;
                            }
                        }
                    } else if self.game_state == GameState::PauseMenu {
                        let _cx = extent.width as f32 / 2.0;
                        let cy = extent.height as f32 / 2.0;
                        
                        // RESUME
                        if my > cy - 30.0 * ui_scale && my < cy {
                            self.game_state = GameState::Playing;
                            if let Some(window) = &self.window {
                                let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                window.set_cursor_visible(false);
                            }
                        }
                        // DUNYAYI PAYLAS (LAN host)
                        else if my > cy && my < cy + 30.0 * ui_scale {
                            if self.net.is_none() {
                                self.coop_host();
                            }
                            self.game_state = GameState::Playing;
                            if let Some(window) = &self.window {
                                let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                window.set_cursor_visible(false);
                            }
                        }
                        // SAVE AND QUIT
                        else if my > cy + 30.0 * ui_scale && my < cy + 60.0 * ui_scale {
                            self.coop_disconnect(); // bağlantıyı kapat (port serbest kalsın)
                            self.save_world();
                            self.save_player_data();
                            self.game_state = GameState::MainMenu;
                        }
                    }
                    return; // Oyun girdilerine geçme
                }

                if self.game_state == GameState::Playing && self.inventory.is_open {
                    if state.is_pressed() {
                        let extent = self.swapchain_extent.unwrap();
                        let ui_scale = ((extent.width as f32) / 600.0).floor().max(2.0);
                        let mx = self.mouse_pos.0 as f32;
                        let my = self.mouse_pos.1 as f32;
                        let cx = extent.width as f32 / 2.0;
                        let cy = extent.height as f32 / 2.0;

                        let remote_machine_click =
                            if button == winit::event::MouseButton::Left {
                                self.handle_remote_machine_inventory_click(
                                    false, mx, my, ui_scale, cx, cy,
                                )
                            } else if button == winit::event::MouseButton::Right {
                                self.handle_remote_machine_inventory_click(
                                    true, mx, my, ui_scale, cx, cy,
                                )
                            } else {
                                false
                            };
                        if remote_machine_click {
                            return;
                        }
                        
                        // get_mut cannot be used directly without a temporary binding because it borrows self mutably
                        // Wait! self.inventory.handle_left_click also borrows self mutably.
                        // We can't borrow self.chest_inventories mutably and self.inventory mutably at the same time if they are fields of self?
                        // Yes we can, they are disjoint fields! 
                        // Let's do it safely:
                        
                        let chest_ref = if let Some(pos) = self.open_chest_pos {
                            self.chest_inventories.get_mut(&pos)
                        } else {
                            None
                        };
                        let furnace_ref = if let Some(pos) = self.open_furnace_pos {
                            self.furnaces.get_mut(&pos)
                        } else {
                            None
                        };
                        let machine_ref = self
                            .open_machine_pos
                            .and_then(|pos| self.mechanical_machines.get_mut(&pos));

                        if button == winit::event::MouseButton::Left {
                            self.inventory.handle_left_click(mx, my, ui_scale, cx, cy, chest_ref, furnace_ref, machine_ref);
                        } else if button == winit::event::MouseButton::Right {
                            self.inventory.handle_right_click(mx, my, ui_scale, cx, cy, chest_ref, furnace_ref, machine_ref);
                        }
                    }
                    return; // Envanter açıkken oyun dünyasına tıklamayı engelle
                }

                if button == winit::event::MouseButton::Left {
                    self.is_left_clicking = state.is_pressed();
                    if !self.is_left_clicking {
                        self.breaking_pos = None;
                        self.breaking_timer = 0.0;
                        self.has_broken_this_click = false;
                    }
                    // Tıklama anında bakıştaki varlığa vur (sürekli değil, menü kapalıyken)
                    if state.is_pressed()
                        && self.game_state == GameState::Playing
                        && !self.inventory.is_open
                        && self.open_chest_pos.is_none()
                    {
                        self.try_attack_entity();
                    }
                }
                
                if button == winit::event::MouseButton::Right {
                    // Dürbün yakınlaştırması için sağ tık basılılığını izle (v0.2.4)
                    self.is_right_holding = state.is_pressed();
                }

                if state.is_pressed() && button == winit::event::MouseButton::Right && self.game_state == GameState::Playing {
                    self.arm_swing = 1.0; // kol vuruş animasyonu (blok koyma/kullanma)
                    // Dürbün elimizdeyse sağ tık YALNIZCA yakınlaştırır (v0.2.4)
                    if self.inventory.get_selected_block_id() == 145 {
                        // zoom, is_right_holding + fov_current ile render'da uygulanır
                    }
                    // Önce bakılan hayvanla etkileşim dene (kırkma/besleme, v0.2.3);
                    // olduysa blok akışı çalışmaz
                    else if self.try_interact_entity() {
                        // hayvanla etkileşildi
                    } else if let (Some(cam_pos), Some(cam_front)) = (self.camera_pos, self.camera_front) {
                        let mut map_x = cam_pos.x.floor() as i32;
                        let mut map_y = cam_pos.y.floor() as i32;
                        let mut map_z = cam_pos.z.floor() as i32;

                        let mut prev_map_x = map_x;
                        let mut prev_map_y = map_y;
                        let mut prev_map_z = map_z;

                        let delta_dist_x = (1.0 / cam_front.x).abs();
                        let delta_dist_y = (1.0 / cam_front.y).abs();
                        let delta_dist_z = (1.0 / cam_front.z).abs();

                        let step_x: i32 = if cam_front.x < 0.0 { -1 } else { 1 };
                        let step_y: i32 = if cam_front.y < 0.0 { -1 } else { 1 };
                        let step_z: i32 = if cam_front.z < 0.0 { -1 } else { 1 };

                        let mut side_dist_x = if cam_front.x < 0.0 {
                            (cam_pos.x - map_x as f32) * delta_dist_x
                        } else {
                            ((map_x as f32 + 1.0) - cam_pos.x) * delta_dist_x
                        };
                        let mut side_dist_y = if cam_front.y < 0.0 {
                            (cam_pos.y - map_y as f32) * delta_dist_y
                        } else {
                            ((map_y as f32 + 1.0) - cam_pos.y) * delta_dist_y
                        };
                        let mut side_dist_z = if cam_front.z < 0.0 {
                            (cam_pos.z - map_z as f32) * delta_dist_z
                        } else {
                            ((map_z as f32 + 1.0) - cam_pos.z) * delta_dist_z
                        };

                        let max_ray_steps = 50;
                        let mut hit = false;
                        // Işının geçtiği İLK su kaynağı (kova doldurma için — ışın sudan geçer)
                        let mut first_water: Option<(i32, i32, i32)> = None;

                        for _ in 0..max_ray_steps {
                            let hit_t = if side_dist_x < side_dist_y && side_dist_x < side_dist_z {
                                let distance = side_dist_x;
                                side_dist_x += delta_dist_x;
                                map_x += step_x;
                                distance
                            } else if side_dist_y < side_dist_x && side_dist_y < side_dist_z {
                                let distance = side_dist_y;
                                side_dist_y += delta_dist_y;
                                map_y += step_y;
                                distance
                            } else {
                                let distance = side_dist_z;
                                side_dist_z += delta_dist_z;
                                map_z += step_z;
                                distance
                            };

                            // === GLOBAL IŞIN (RAYCAST) SİSTEMİ ===
                            if map_z >= -128 && map_z < 384 {
                                let chunk_x = (map_x as f32 / 16.0).floor() as i32;
                                let chunk_y = (map_y as f32 / 16.0).floor() as i32;
                                let chunk_z = (map_z as f32 / 16.0).floor() as i32;
                                let local_x = map_x.rem_euclid(16);
                                let local_y = map_y.rem_euclid(16);
                                let local_z = map_z.rem_euclid(16);

                                let mut hit_detected = false;
                                if let Some(chunk_data) = self.chunk_cache.get(&(chunk_x, chunk_y, chunk_z)) {
                                    let block_index = (local_z * 256) + (local_y * 16) + local_x;
                                    let existing_block = chunk_data[block_index as usize] & 0xFF;
                                    let is_water = existing_block == 6 || (existing_block >= 100 && existing_block <= 106);
                                    // Kova doldurma için ışının kestiği ilk SU KAYNAĞI'nı kaydet
                                    if existing_block == 6 && first_water.is_none() {
                                        first_water = Some((map_x, map_y, map_z));
                                    }
                                    if existing_block != 0 && !is_water {
                                        hit_detected = true;
                                    }
                                }

                                if hit_detected {
                                    if button == winit::event::MouseButton::Right {
                                        let selected_block = self.inventory.get_selected_block_id();
                                        
                                        let chunk_x = (map_x as f32 / 16.0).floor() as i32;
                                        let chunk_y = (map_y as f32 / 16.0).floor() as i32;
                                        let chunk_z = (map_z as f32 / 16.0).floor() as i32;
                                        let target_block = self.get_block_from_cache(chunk_x, chunk_y, chunk_z, map_x.rem_euclid(16), map_y.rem_euclid(16), map_z.rem_euclid(16));

                                        // === TARIM ETKİLEŞİMLERİ (v0.2.3) ===
                                        // Çapa: çim/toprağı sürülmüş toprağa çevir
                                        if crate::blocks::is_hoe(selected_block) {
                                            if self.use_hoe(map_x, map_y, map_z) && self.game_mode != GameMode::Creative {
                                                self.inventory.wear_selected();
                                            }
                                            break;
                                        }
                                        // Boş kova: ışının kestiği ilk su kaynağını al
                                        if selected_block == 63 || selected_block == 64 {
                                            if let Some((wx, wy, wz)) = first_water {
                                                self.fill_bucket(wx, wy, wz);
                                            } else {
                                                println!("Kova için su kaynağı görmen gerekiyor.");
                                            }
                                            break;
                                        }
                                        // Dolu kova: vurulan yüzün önündeki hücreye su dök
                                        if selected_block == 108 || selected_block == 109 {
                                            self.pour_bucket(prev_map_x, prev_map_y, prev_map_z);
                                            break;
                                        }
                                        // Meyve ağacı: meşe yaprağından kırmadan elma topla
                                        // (meyvesi yoksa akış devam eder — yaprağa blok koymak mümkün kalır)
                                        if target_block == 7 && self.harvest_fruit(map_x, map_y, map_z) {
                                            break;
                                        }
                                        // Ekin ekme: sürülmüş toprağa tohum/patates/domates
                                        if let Some(crop_block) = crate::blocks::crop_of_item(selected_block) {
                                            if target_block == 90 {
                                                if self.plant_crop(map_x, map_y, map_z, crop_block) {
                                                    if self.game_mode != GameMode::Creative {
                                                        self.inventory.consume_selected();
                                                    }
                                                }
                                                break;
                                            }
                                            // sürülmüş toprak değilse: patates/domates YENEBİLİR (aşağıda)
                                        }

                                        // KAPI KONTROLÜ (v0.2.2): sağ tık aç/kapa (iki yarısı birden)
                                        if crate::blocks::is_door(target_block) {
                                            self.toggle_door(map_x, map_y, map_z);
                                            break;
                                        }

                                        // ÖRS KONTROLÜ (v0.2.2): seçili hasarlı alet/zırhı malzeme karşılığı onar
                                        if target_block == 89 {
                                            let sel = self.inventory.selected_slot;
                                            if let Some(item) = self.inventory.slots[sel] {
                                                let max = crate::blocks::max_durability(item.block_id);
                                                let left = if item.data == 0 { max } else { item.data };
                                                if max > 0 && left < max {
                                                    if let Some(mat) = crate::blocks::repair_material(item.block_id) {
                                                        if self.inventory.consume_item(mat, 1) {
                                                            // Malzeme başına %40 onarım
                                                            let healed = (left + max * 2 / 5).min(max);
                                                            self.inventory.slots[sel] = Some(crate::inventory::ItemStack {
                                                                block_id: item.block_id,
                                                                count: item.count,
                                                                data: healed,
                                                            });
                                                            if let Some(audio) = &self.audio_engine {
                                                                audio.play_sound("sounds/place.ogg");
                                                            }
                                                            println!("🔨 {} onarıldı ({}/{}).", crate::blocks::def(item.block_id).name, healed, max);
                                                        } else {
                                                            println!("Onarım için envanterde {} gerekli.", crate::blocks::def(mat).name);
                                                        }
                                                    }
                                                } else if max > 0 {
                                                    println!("{} zaten sağlam.", crate::blocks::def(item.block_id).name);
                                                }
                                            }
                                            break;
                                        }

                                        // FIRIN KONTROLÜ (v0.2.2): çakmakla tutuştur, değilse paneli aç
                                        if target_block == 37 && !self.keys_down.contains(&KeyCode::ShiftLeft) {
                                            let pos = (map_x, map_y, map_z);
                                            if selected_block == 62 {
                                                // Çakmak: bekleyen yakıtı anında tutuşturur
                                                if self.ignite_furnace(pos) {
                                                    if self.game_mode != GameMode::Creative {
                                                        self.inventory.wear_selected();
                                                    }
                                                    if let Some(audio) = &self.audio_engine {
                                                        audio.play_sound("sounds/place.ogg");
                                                    }
                                                    println!("🔥 Fırın tutuşturuldu!");
                                                } else {
                                                    println!("Fırında tutuşturulacak yakıt yok (yakıt slotuna kalas/kütük/kömür koy).");
                                                }
                                            } else {
                                                self.furnaces.entry(pos).or_default();
                                                self.open_furnace_pos = Some(pos);
                                                self.inventory.is_open = true;
                                                if let Some(window) = &self.window {
                                                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                                                    window.set_cursor_visible(true);
                                                }
                                            }
                                            break;
                                        }

                                        if crate::blocks::is_mechanical_machine(target_block)
                                            && !self.keys_down.contains(&KeyCode::ShiftLeft)
                                        {
                                            let pos = crate::automation::mechanical::BlockPos::new(
                                                map_x, map_y, map_z,
                                            );
                                            self.ensure_machine_at(pos, target_block);
                                            self.open_machine_pos = Some(pos);
                                            self.open_furnace_pos = None;
                                            self.open_chest_pos = None;
                                            self.inventory.is_open = true;
                                            if let Some(window) = &self.window {
                                                let _ = window.set_cursor_grab(CursorGrabMode::None);
                                                window.set_cursor_visible(true);
                                            }
                                            break;
                                        }

                                        // SANDIK KONTROLÜ
                                        if target_block == 39 && !self.keys_down.contains(&KeyCode::ShiftLeft) {
                                            let pos = (map_x, map_y, map_z);
                                            if !self.chest_inventories.contains_key(&pos) {
                                                // Ganimet bayraklı yapı sandığı (v0.2.4): ilk açılışta dolar
                                                let orient = self.get_orient(map_x, map_y, map_z);
                                                if orient & 8 != 0 {
                                                    let loot = self.generate_loot(map_x, map_y, map_z);
                                                    self.chest_inventories.insert(pos, loot);
                                                    self.set_orient(map_x, map_y, map_z, orient & 3); // bayrağı düşür
                                                    println!("🪙 Ganimet sandığı keşfedildi!");
                                                } else {
                                                    self.chest_inventories.insert(pos, vec![None; 24]);
                                                }
                                            }
                                            self.open_chest_pos = Some(pos);
                                            self.inventory.is_open = true;
                                            // Kapak açılma animasyonunu başlat + ses
                                            if self.chest_anim_pos != Some(pos) { self.chest_anim_t = 0.0; }
                                            self.chest_anim_pos = Some(pos);
                                            self.chest_anim_opening = true;
                                            // Sandığın chunk'ını yeniden ör → som küp yerine oyuk açık model
                                            let cc = (pos.0.div_euclid(16), pos.1.div_euclid(16), pos.2.div_euclid(16));
                                            self.dirty_meshes.insert(cc);
                                            self.mesh_dirty = true;
                                            if let Some(audio) = &self.audio_engine {
                                                audio.play_sound("sounds/place.ogg");
                                            }
                                            if let Some(window) = &self.window {
                                                let _ = window.set_cursor_grab(CursorGrabMode::None);
                                                window.set_cursor_visible(true);
                                            }
                                            break;
                                        }
                                        
                                        // YEMEK YEME KONTROLÜ (v0.2.3: tüm yiyecekler — merkezi tablo)
                                        if crate::blocks::food_value(selected_block) > 0.0 {
                                            let fval = crate::blocks::food_value(selected_block);
                                            if self.player_state.hunger < self.player_state.max_hunger {
                                                // Pişmiş etin fırın KALİTESİ besleyiciliği ölçekler (%70-%100)
                                                let q_data = self.inventory.slots[self.inventory.selected_slot]
                                                    .map(|i| i.data)
                                                    .unwrap_or(0);
                                                if self.inventory.consume_selected() {
                                                    let mult = if q_data > 0 && matches!(selected_block, 130 | 132 | 134 | 136) {
                                                        0.7 + 0.3 * (q_data.min(100) as f32) / 100.0
                                                    } else {
                                                        1.0
                                                    };
                                                    let gained = fval * mult;
                                                    self.player_state.hunger =
                                                        (self.player_state.hunger + gained).min(self.player_state.max_hunger);
                                                    if let Some(audio) = &self.audio_engine {
                                                        audio.play_sound("sounds/eat.ogg");
                                                    }
                                                    println!("🍽️ {} yedin! +{:.0} Tokluk", crate::blocks::def(selected_block).name, gained);
                                                }
                                            } else {
                                                println!("Miden tamamen dolu, daha fazla yiyemezsin!");
                                            }
                                        }
                                        // KAPI YERLEŞTİRME (v0.2.2): alt + üst hücre birden, yön + menteşe hesaplı
                                        else if crate::blocks::is_door(selected_block) && !crate::blocks::door_is_top(selected_block)
                                            && prev_map_z >= -128 && prev_map_z + 1 < 384
                                        {
                                            let bx = prev_map_x;
                                            let by = prev_map_y;
                                            let bz = prev_map_z;
                                            let cell0 = self.get_block_at(bx, by, bz);
                                            let cell1 = self.get_block_at(bx, by, bz + 1);
                                            let is_free = |b: u32| b == 0 || b == 6 || (b >= 100 && b <= 106);
                                            let below = self.get_block_at(bx, by, bz - 1);
                                            let solid_floor = below != 0 && below != 6
                                                && !matches!(crate::blocks::def(below).render, crate::blocks::RenderType::Cross { .. });
                                            if is_free(cell0) && is_free(cell1) && solid_floor {
                                                // Kapalı panel oyuncuya yakın kenara yaslanır (bakışın geldiği taraf)
                                                let facing: u32 = if cam_front.x.abs() > cam_front.y.abs() {
                                                    if cam_front.x > 0.0 { 2 } else { 3 }
                                                } else if cam_front.y > 0.0 { 0 } else { 1 };
                                                // Menteşe: tıklanan noktanın panel eksenindeki yarısı
                                                let hit_px = cam_pos.x + cam_front.x * hit_t;
                                                let hit_py = cam_pos.y + cam_front.y * hit_t;
                                                let mut hinge: u32 = match facing {
                                                    0 | 1 => if (hit_px - bx as f32) >= 0.5 { 1 } else { 0 },
                                                    _ => if (hit_py - by as f32) >= 0.5 { 1 } else { 0 },
                                                };
                                                // Çift kapı: panel ekseninde komşuda kapı varsa menteşeyi karşıt yap
                                                let (axx, axy) = match facing { 0 | 1 => (1, 0), _ => (0, 1) };
                                                if crate::blocks::is_door(self.get_block_at(bx - axx, by - axy, bz)) {
                                                    hinge = 1;
                                                } else if crate::blocks::is_door(self.get_block_at(bx + axx, by + axy, bz)) {
                                                    hinge = 0;
                                                }
                                                let orient = facing | (hinge << 3);

                                                let placed_ok = if self.game_mode == GameMode::Creative {
                                                    self.inventory.slots[self.inventory.selected_slot].is_some()
                                                } else {
                                                    self.inventory.consume_selected()
                                                };
                                                if placed_ok {
                                                    self.set_block_at(bx, by, bz, selected_block);
                                                    self.set_orient(bx, by, bz, orient);
                                                    self.set_block_at(bx, by, bz + 1, selected_block + 1);
                                                    self.set_orient(bx, by, bz + 1, orient);
                                                    // Kapılar destek sisteminde çökme yaşamasın
                                                    self.set_support(bx, by, bz, 15);
                                                    self.set_support(bx, by, bz + 1, 15);
                                                    if let Some(audio) = &self.audio_engine {
                                                        audio.play_sound("sounds/place.ogg");
                                                    }
                                                    // Co-op: iki hücreyi de yönüyle yay
                                                    self.player_block_edit(bx, by, bz, (selected_block & 0xFF) | (orient << 28));
                                                    self.player_block_edit(bx, by, bz + 1, ((selected_block + 1) & 0xFF) | (orient << 28));
                                                }
                                            } else {
                                                println!("Kapı için üst üste iki boş hücre ve katı zemin gerekli.");
                                            }
                                        }
                                        // CRAFTING VE BLOK KOYMA
                                        else if selected_block != 0 && prev_map_z >= -128 && prev_map_z < 384 {
                                            
                                            let final_place_block = selected_block;
                                            let mut placement_x = prev_map_x;
                                            let mut placement_y = prev_map_y;
                                            let mut placement_z = prev_map_z;
                                            let replace_target = false;
                                            let mut should_place = true;

                                            // Salt eşyalar (alet/zırh/malzeme/halat) ve su yere konulamaz
                                            if crate::blocks::is_pure_item(selected_block)
                                                || selected_block == 6
                                                || (selected_block >= 100 && selected_block <= 106)
                                            {
                                                should_place = false;
                                            }
                                            // Bitkiler (cross-quad): altında katı destek yoksa konulamaz (havada/üst üste olmasın)
                                            if matches!(crate::blocks::def(selected_block).render, crate::blocks::RenderType::Cross { .. }) {
                                                let below = self.get_block_at(prev_map_x, prev_map_y, prev_map_z - 1);
                                                let solid_support = below != 0 && below != 6
                                                    && !matches!(crate::blocks::def(below).render, crate::blocks::RenderType::Cross { .. });
                                                if !solid_support {
                                                    should_place = false;
                                                }
                                            }

                                            if replace_target {
                                                placement_x = map_x;
                                                placement_y = map_y;
                                                placement_z = map_z;
                                            }

                                            if should_place {
                                            // === SNEAK: ÜSTÜNDE DURDUĞUN BLOĞA BAKINCA BAKTIĞIN YÖNE KOY ===
                                            // Kenarda dur → sneak → ayağının dibindeki bloğa bak → gitmesini istediğin yöne dön → koy.
                                            let sneaking = self.keys_down.contains(&KeyCode::ControlLeft);
                                            if sneaking {
                                                let feet_bx = cam_pos.x.floor() as i32;
                                                let feet_by = cam_pos.y.floor() as i32;
                                                let feet_bz = (cam_pos.z - 1.7).floor() as i32;
                                                if map_x == feet_bx && map_y == feet_by && map_z == feet_bz {
                                                    let dx = if cam_front.x.abs() > cam_front.y.abs() { if cam_front.x > 0.0 { 1 } else { -1 } } else { 0 };
                                                    let dy = if cam_front.y.abs() >= cam_front.x.abs() { if cam_front.y > 0.0 { 1 } else { -1 } } else { 0 };
                                                    if (dx != 0 || dy != 0) && self.get_block_at(map_x + dx, map_y + dy, map_z) == 0 {
                                                        placement_x = map_x + dx;
                                                        placement_y = map_y + dy;
                                                        placement_z = map_z;
                                                    }
                                                }
                                            }
                                            // === BLOK YÖNÜ: türe göre yerleştirme yönü (bit 28-31) ===
                                            // Işının girdiği yüzün normali (yerleştirme hücresi, vurulan
                                            // hücrenin bu yüzünün önündedir)
                                            let normal = (prev_map_x - map_x, prev_map_y - map_y, prev_map_z - map_z);
                                            let place_orient: u32 = match crate::blocks::orient_kind(final_place_block) {
                                                crate::blocks::OrientKind::Axis => {
                                                    // Kütük tıklanan yüzün eksenine uzanır (yerde dikey, duvarda yatay)
                                                    if normal.0 != 0 { 1 } else if normal.1 != 0 { 2 } else { 0 }
                                                }
                                                crate::blocks::OrientKind::Facing => {
                                                    // Sandık/fırın/askı ön yüzü oyuncuya baksın (bakışın tersi)
                                                    if cam_front.x.abs() > cam_front.y.abs() {
                                                        if cam_front.x > 0.0 { 3 } else { 2 }
                                                    } else if cam_front.y > 0.0 { 1 } else { 0 }
                                                }
                                                crate::blocks::OrientKind::SlabZ => {
                                                    if normal.2 == 1 { 0 }       // bloğun üstüne → alt yarım
                                                    else if normal.2 == -1 { 1 } // tavana → üst yarım
                                                    else {
                                                        // yan yüze: tıklanan noktanın yüksekliğine göre
                                                        let hit_z = cam_pos.z + cam_front.z * hit_t;
                                                        if hit_z - placement_z as f32 >= 0.5 { 1 } else { 0 }
                                                    }
                                                }
                                                crate::blocks::OrientKind::SlabSide => {
                                                    // Duvara koyunca duvara yapışık yarım; yere/tavana
                                                    // koyunca oyuncuya yakın yarım
                                                    if normal.0 == 1 { 2 }
                                                    else if normal.0 == -1 { 3 }
                                                    else if normal.1 == 1 { 0 }
                                                    else if normal.1 == -1 { 1 }
                                                    else if cam_front.x.abs() > cam_front.y.abs() {
                                                        if cam_front.x > 0.0 { 2 } else { 3 }
                                                    } else if cam_front.y > 0.0 { 0 } else { 1 }
                                                }
                                                // Kapılar özel yerleştirme akışında ele alınır (aşağıda değil)
                                                crate::blocks::OrientKind::Door => 0,
                                                // Durum blokları (sürülmüş toprak vb.) sıfır durumla başlar
                                                crate::blocks::OrientKind::State => 0,
                                                crate::blocks::OrientKind::None => 0,
                                            };

                                            // Gövdeyle (AABB) çakışan hedefi engelle (içine girmesin)
                                            let p_width = 0.8;
                                            let p_height = 1.6;
                                            let intersect_x = (placement_x as f32) < (cam_pos.x + p_width / 2.0) && (placement_x as f32 + 1.0) > (cam_pos.x - p_width / 2.0);
                                            let intersect_y = (placement_y as f32) < (cam_pos.y + p_width / 2.0) && (placement_y as f32 + 1.0) > (cam_pos.y - p_width / 2.0);
                                            let intersect_z = (placement_z as f32) < (cam_pos.z + 0.2) && (placement_z as f32 + 1.0) > (cam_pos.z - p_height);
                                            let is_inside_player = intersect_x && intersect_y && intersect_z;
                                            // Co-op: UZAK oyuncuların AABB'sine de blok konulamaz (gömme engeli)
                                            let is_inside_remote = self.remote_players.values().any(|rp| {
                                                (placement_x as f32) < (rp.x + p_width / 2.0) && (placement_x as f32 + 1.0) > (rp.x - p_width / 2.0)
                                                    && (placement_y as f32) < (rp.y + p_width / 2.0) && (placement_y as f32 + 1.0) > (rp.y - p_width / 2.0)
                                                    && (placement_z as f32) < (rp.z + 0.2) && (placement_z as f32 + 1.0) > (rp.z - p_height)
                                            });

                                            if (!is_inside_player && !is_inside_remote) || replace_target { // replace_target ise player içinde olsa bile izin verilebilir
                                                let p_chunk_x = (placement_x as f32 / 16.0).floor() as i32;
                                                let p_chunk_y = (placement_y as f32 / 16.0).floor() as i32;
                                                let p_chunk_z = (placement_z as f32 / 16.0).floor() as i32;
                                                let p_local_x = placement_x.rem_euclid(16);
                                                let p_local_y = placement_y.rem_euclid(16);
                                                let p_local_z = placement_z.rem_euclid(16);

                                                if let Some(p_chunk_data) = self.chunk_cache.get_mut(&(p_chunk_x, p_chunk_y, p_chunk_z)) {
                                                    let p_index = (p_local_z * 256) + (p_local_y * 16) + p_local_x;
                                                    
                                                    let existing_block = p_chunk_data[p_index as usize] & 0xFF;
                                                    let is_water = existing_block == 6 || (existing_block >= 100 && existing_block <= 106);
                                                    
                                                    if existing_block == 0 || is_water || replace_target {
                                                    // Yaratıcılık modunda eşya tükenmez (sınırsız)
                                                    let placed_ok = if self.game_mode == GameMode::Creative {
                                                        self.inventory.slots[self.inventory.selected_slot].is_some()
                                                    } else {
                                                        self.inventory.consume_selected()
                                                    };
                                                    if placed_ok {
                                                        if let Some(audio) = &self.audio_engine {
                                                            audio.play_sound("sounds/place.ogg");
                                                        }
                                                        p_chunk_data[p_index as usize] = (p_chunk_data[p_index as usize] & 0x0FFFFF00) | (final_place_block as u32 & 0xFF) | (place_orient << 28);
                                                        self.mark_chunk_persistent((p_chunk_x, p_chunk_y, p_chunk_z));
                                                        self.sync_mechanical_node_at(
                                                            placement_x,
                                                            placement_y,
                                                            placement_z,
                                                        );

                                                        if final_place_block == 9 {
                                                            self.light_sources.insert((placement_x, placement_y, placement_z));
                                                            self.propagate_torchlight(placement_x, placement_y, placement_z, 15);
                                                            self.propagate_heat(placement_x, placement_y, placement_z, 160); // Torch emits heat
                                                        } else {
                                                            let is_transparent = crate::blocks::light_transparent(final_place_block);
                                                            self.light_sources.remove(&(placement_x, placement_y, placement_z));
                                                            if !is_transparent {
                                                                self.remove_torchlight(placement_x, placement_y, placement_z);
                                                                self.remove_sunlight(placement_x, placement_y, placement_z);
                                                            }
                                                        }

                                                        // KOYMA İÇİNDEKİ CACHE TEMİZLİĞİ:
                                                        self.invalidate_mesh_cache_for_block(
                                                            p_chunk_x, p_chunk_y, p_chunk_z,
                                                            p_local_x, p_local_y, p_local_z,
                                                        );
                                                        self.mesh_dirty = true;
                                                        self.queue_surrounding_blocks(
                                                            placement_x, placement_y, placement_z,
                                                        );
                                                        self.evaluate_and_propagate_support(placement_x, placement_y, placement_z);

                                                        // Co-op: yerleştirilen bloğu YÖNÜYLE kaydet + yay
                                                        // (yön, blok id'sinin kullanılmayan üst 4 bitinde taşınır)
                                                        self.player_block_edit(placement_x, placement_y, placement_z, (final_place_block as u32 & 0xFF) | (place_orient << 28));

                                                        // Blok oyuncuyla çakışıyorsa oyuncuyu yatayda en yakın boş tarafa it (içinde sıkışma)
                                                        let pw = 0.4;
                                                        let bx0 = placement_x as f32; let bx1 = bx0 + 1.0;
                                                        let by0 = placement_y as f32; let by1 = by0 + 1.0;
                                                        let bz0 = placement_z as f32; let bz1 = bz0 + 1.0;
                                                        let ov_x = (cam_pos.x + pw > bx0) && (cam_pos.x - pw < bx1);
                                                        let ov_y = (cam_pos.y + pw > by0) && (cam_pos.y - pw < by1);
                                                        let ov_z = (cam_pos.z + 0.2 > bz0) && (cam_pos.z - p_height < bz1);
                                                        if ov_x && ov_y && ov_z {
                                                            let pen_xp = bx1 - (cam_pos.x - pw);
                                                            let pen_xn = (cam_pos.x + pw) - bx0;
                                                            let pen_yp = by1 - (cam_pos.y - pw);
                                                            let pen_yn = (cam_pos.y + pw) - by0;
                                                            let mut np = cam_pos;
                                                            if pen_xp.min(pen_xn) <= pen_yp.min(pen_yn) {
                                                                np.x = if pen_xp < pen_xn { bx1 + pw + 0.001 } else { bx0 - pw - 0.001 };
                                                            } else {
                                                                np.y = if pen_yp < pen_yn { by1 + pw + 0.001 } else { by0 - pw - 0.001 };
                                                            }
                                                            self.camera_pos = Some(np);
                                                            self.prev_camera_pos = Some(np);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        } // should_place
                                        } // else if
                                    } // if button == Right
                                    hit = true;
                                    break;
                                }
                            }
                            prev_map_x = map_x;
                            prev_map_y = map_y;
                            prev_map_z = map_z;
                        }
                        if !hit {
                            // Katı blok vurulmasa da açık suya kova daldırılabilir (v0.2.3)
                            let sel = self.inventory.get_selected_block_id();
                            if (sel == 63 || sel == 64) && first_water.is_some() {
                                let (wx, wy, wz) = first_water.unwrap();
                                self.fill_bucket(wx, wy, wz);
                            } else {
                                println!("Işın boşluğa gitti.");
                            }
                        }
                    }
                }
            }

            // Oyun motorunun asıl kalbi (Frame çizimi) burada atacak
            WindowEvent::RedrawRequested => {
                if self.net.as_ref().map_or(true, |net| net.is_host) {
                    self.process_block_ticks();
                }
                self.update_mechanical_graph();
                self.update_pipe_graph();
                self.update_electrical_graph();
                unsafe {
                    // Güvenli referanslarımızı açıyoruz
                    let device = self.device.as_ref().unwrap().clone();
                    let swapchain_loader = self.swapchain_loader.as_ref().unwrap().clone();
                    let swapchain = self.swapchain.unwrap();
                    let command_buffer = self.command_buffer.unwrap();
                    let in_flight_fence = self.in_flight_fence.unwrap();
                    let image_available_sem = self.image_available_semaphore.unwrap();
                    let render_finished_sem = self.render_finished_semaphore.unwrap();

                    device
                        .wait_for_fences(&[in_flight_fence], true, std::u64::MAX)
                        .unwrap();

                    // 2. Swapchain'den sıradaki boş tuvalin (Image) indeksini istiyoruz
                    let acquire_result = swapchain_loader.acquire_next_image(
                        swapchain,
                        std::u64::MAX,
                        image_available_sem,
                        vk::Fence::null(),
                    );

                    let (image_index, _is_suboptimal) = match acquire_result {
                        Ok(result) => result,
                        Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                            println!(
                                "RedrawRequested: Swapchain güncel değil, yeniden oluşturuluyor."
                            );
                            self.recreate_swapchain();
                            if let Some(window) = &self.window {
                                window.request_redraw();
                            }
                            return;
                        }
                        Err(e) => panic!("Swapchain acquire failed: {:?}", e),
                    };

                    if self.window_resized {
                        self.window_resized = false;
                        self.recreate_swapchain();
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                        return;
                    }

                    device.reset_fences(&[in_flight_fence]).unwrap(); // YENİ YERİ: Early return'lerden sonra!

                    // === FPS KAMERA FİZİĞİ VE MATRİSLER ===

                    let now = Instant::now();
                    let delta_time = now
                        .duration_since(self.last_frame_time.unwrap())
                        .as_secs_f32()
                        .min(0.05);
                    self.last_frame_time = Some(now);
                    self.update_mechanical_sources(delta_time);
                    self.update_mechanical_machines(delta_time);
                    self.update_mechanical_pumps(delta_time);
                    self.update_mechanical_generators();
                    self.advance_mechanical_animation(delta_time);

                    // === AABB FİZİK VE HAREKET MOTORU ===

                    self.physics_accumulator += delta_time;
                    let tick_rate = 1.0 / 64.0;

                    while self.physics_accumulator >= tick_rate {
                        self.update_physics(tick_rate);
                        self.physics_accumulator -= tick_rate;
                    }

                    // === VARLIK (ENTITY) GÜNCELLEMESİ === (co-op: yalnızca host yürütür;
                    // client'lar host'tan gelen EntityStates ile render eder)
                    let run_entities = self.net.as_ref().map_or(true, |n| n.is_host);
                    if self.game_state == GameState::Playing && run_entities {
                        self.update_entities(delta_time);
                    }

                    // Çömelme durumu (avatar animasyonu + ağ senkronu için her kare güncellenir)
                    self.is_sneaking = self.game_state == GameState::Playing
                        && self.keys_down.contains(&KeyCode::ControlLeft);

                    // === CO-OP AĞ SENKRONU (v0.2.1) ===
                    self.update_net(delta_time);

                    // Physics updated self, so we read the latest state:
                    let cam_pos = self.camera_pos.unwrap();
                    let cam_front = self.camera_front.unwrap();
                    let cam_up = self.camera_up.unwrap();

                    // ============================================

                    let current_extent = self.swapchain_extent.unwrap();

                    // === 1. MPSC KANALINDAN GELEN PAKETLERİ OKU ===
                    let mut new_chunks_arrived = false;
                    if self.chunk_receiver.is_some() {
                        while let Ok((coords, token, data)) =
                            self.chunk_receiver.as_ref().unwrap().try_recv()
                        {
                            if !self.claim_chunk_job(coords, token) {
                                continue;
                            }
                            self.deactivate_mechanical_chunk(coords);
                            self.chunk_cache.insert(coords, data);
                            self.activate_mechanical_chunk(coords);
                            new_chunks_arrived = true;

                            let (cx, cy, cz) = coords;
                            // Işık Kaynaklarını (9) Tara ve Ekle
                            for z in 0..16 {
                                for y in 0..16 {
                                    for x in 0..16 {
                                        let block_index = (z * 256) + (y * 16) + x;
                                        let block_type = (data[block_index as usize] & 0xFF) as u32;
                                        if block_type == 9 {
                                            self.light_sources.insert((
                                                cx * 16 + x,
                                                cy * 16 + y,
                                                cz * 16 + z,
                                            ));
                                            self.propagate_heat(cx * 16 + x, cy * 16 + y, cz * 16 + z, 160); // Torch generates heat
                                        }
                                    }
                                }
                            }

                            // YENİ: Akıllı Komşu Temizliği (Smart Neighbor Invalidation)
                            let (cx, cy, cz) = coords;
                            let neighbors = [
                                (cx - 1, cy, cz), (cx + 1, cy, cz),
                                (cx, cy - 1, cz), (cx, cy + 1, cz),
                                (cx, cy, cz - 1), (cx, cy, cz + 1)
                            ];
                            for n in neighbors {
                                if self.mesh_cache.contains_key(&n) {
                                    self.dirty_meshes.insert(n);
                                    self.urgent_upload_chunks.insert(n);
                                }
                            }
                        }
                    }

                    let mut new_meshes_arrived = false;
                    if self.mesh_receiver.is_some() {
                        while let Ok((coords, mesh)) =
                            self.mesh_receiver.as_ref().unwrap().try_recv()
                        {
                            let v_count = mesh.vertices.len();
                            let op_count = mesh.indices.len();
                            let tr_count = mesh.transparent_indices.len();
                            let i_count = op_count + tr_count;

                            if v_count > 0 && i_count > 0 {
                                let v_size_bytes = (v_count * std::mem::size_of::<Vertex>()) as u32;
                                let i_size_bytes = (i_count * std::mem::size_of::<u32>()) as u32;

                                // Eski tahsisi al ama HENÜZ serbest bırakma (Flickering önlemek için yeni hafıza başka yerden gelsin)
                                let old_alloc = self.chunk_allocations.get(&coords).cloned();

                                let v_offset_bytes = self
                                    .vertex_allocator
                                    .as_mut()
                                    .unwrap()
                                    .allocate(v_size_bytes);
                                let i_offset_bytes = self
                                    .index_allocator
                                    .as_mut()
                                    .unwrap()
                                    .allocate(i_size_bytes);

                                if let (Some(v_off), Some(i_off)) = (v_offset_bytes, i_offset_bytes)
                                {
                                    // Upload Vertices
                                    let v_ptr = device
                                        .map_memory(
                                            self.vertex_megabuffer_memory.unwrap(),
                                            v_off as u64,
                                            v_size_bytes as u64,
                                            vk::MemoryMapFlags::empty(),
                                        )
                                        .unwrap();
                                    std::ptr::copy_nonoverlapping(
                                        mesh.vertices.as_ptr(),
                                        v_ptr.cast(),
                                        v_count,
                                    );
                                    device.unmap_memory(self.vertex_megabuffer_memory.unwrap());

                                    // Upload Indices
                                    let i_ptr = device
                                        .map_memory(
                                            self.index_megabuffer_memory.unwrap(),
                                            i_off as u64,
                                            i_size_bytes as u64,
                                            vk::MemoryMapFlags::empty(),
                                        )
                                        .unwrap();
                                    let i_ptr_u32 = i_ptr as *mut u32;
                                    std::ptr::copy_nonoverlapping(
                                        mesh.indices.as_ptr(),
                                        i_ptr_u32,
                                        op_count,
                                    );
                                    std::ptr::copy_nonoverlapping(
                                        mesh.transparent_indices.as_ptr(),
                                        i_ptr_u32.add(op_count),
                                        tr_count,
                                    );
                                    device.unmap_memory(self.index_megabuffer_memory.unwrap());

                                    self.chunk_allocations.insert(
                                        coords,
                                        ChunkAllocation {
                                            vertex_offset: v_off
                                                / std::mem::size_of::<Vertex>() as u32,
                                            index_offset: i_off / std::mem::size_of::<u32>() as u32,
                                            vertex_count: v_count as u32,
                                            opaque_index_count: op_count as u32,
                                            transparent_index_count: tr_count as u32,
                                            vertex_size_bytes: v_size_bytes,
                                            index_size_bytes: i_size_bytes,
                                        },
                                    );
                                    
                                    // YENİ TAHSISE VERİLERİ YAZDIKTAN SONRA ESKİSİNİ SİLİYORUZ (FLICKERING ÇÖZÜMÜ)
                                    if let Some(alloc) = old_alloc {
                                        self.vertex_allocator.as_mut().unwrap().free(
                                            alloc.vertex_offset as u32 * std::mem::size_of::<Vertex>() as u32,
                                            alloc.vertex_size_bytes,
                                        );
                                        self.index_allocator.as_mut().unwrap().free(
                                            alloc.index_offset as u32 * std::mem::size_of::<u32>() as u32,
                                            alloc.index_size_bytes,
                                        );
                                    }
                                } else {
                                    println!("⚠️ MEGABUFFER DOLDU! Chunk atlanıyor: {:?}", coords);
                                }
                            } else {
                                // v_count veya i_count 0 ise mesh tamamen boşalmıştır, eski belleği de temizle!
                                if let Some(alloc) = self.chunk_allocations.remove(&coords) {
                                    self.vertex_allocator.as_mut().unwrap().free(
                                        alloc.vertex_offset as u32 * std::mem::size_of::<Vertex>() as u32,
                                        alloc.vertex_size_bytes,
                                    );
                                    self.index_allocator.as_mut().unwrap().free(
                                        alloc.index_offset as u32 * std::mem::size_of::<u32>() as u32,
                                        alloc.index_size_bytes,
                                    );
                                }
                            }

                            self.mesh_cache.insert(coords, mesh);
                            self.generating_meshes.remove(&coords);
                            new_meshes_arrived = true;
                            
                            // HER YENİ MESH GELDİĞİNDE GPU'YA BİLDİR! (Yoksa oyuncu hareket ederken ilerideki chunklar görünmez olur)
                            self.urgent_gpu_upload = true;
                            
                            if self.urgent_upload_chunks.contains(&coords) {
                                self.urgent_upload_chunks.remove(&coords);
                            }
                        }
                    }

                    if new_chunks_arrived || new_meshes_arrived {
                        self.mesh_dirty = true;
                    }

                    // === 1.5 LOADING -> PLAYING GEÇİŞİ ===
                    if self.game_state == GameState::Loading {
                        if self.mesh_cache.len() > 200 {
                            self.game_state = GameState::Playing;
                            println!("✅ Dünya başarıyla yüklendi! ({} mesh hazır)", self.mesh_cache.len());

                            // Co-op client: dünya yüklendi, host'un değişikliklerini iste
                            if let Some(net) = &self.net {
                                if !net.is_host {
                                    net.send_all(&crate::net::NetMessage::RequestWorld);
                                }
                            }
                            
                            if self.is_new_world {
                                println!("🌍 Yeni dünyadasınız, güvenli zemin aranıyor...");
                                // find_spawn'ın seçtiği sütunda tara — sabit (0,0) DEĞİL
                                // (eski kod oyuncuyu orijine ışınlayıp yaprakları da atladığı
                                // için ağaç denk gelince kanopinin içine gömüyordu).
                                // settle_spawn_z yaprağı zemin sayar: ağaç varsa tepesine iner.
                                let sp = self.camera_pos.unwrap_or(cgmath::Point3::new(0.5, 0.5, 100.0));
                                let spawn_z = self.settle_spawn_z(sp.x.floor() as i32, sp.y.floor() as i32, 100.0);
                                println!("📍 Karakter ({:.1}, {:.1}, {:.1}) noktasına indiriliyor.", sp.x, sp.y, spawn_z);
                                self.camera_pos = Some(cgmath::Point3::new(sp.x, sp.y, spawn_z));
                                self.prev_camera_pos = self.camera_pos;
                                self.is_new_world = false;
                            }
                        }
                    }

                    // === 2. RADAR VE İŞÇİ ATAMASI (ASENKRON ÜRETİM) ===
                    let player_chunk_x = (cam_pos.x / 16.0).floor() as i32;
                    let player_chunk_y = (cam_pos.y / 16.0).floor() as i32;
                    let player_chunk_z = (cam_pos.z / 16.0).floor() as i32;
                    let clamped_chunk_z = player_chunk_z.clamp(-8, 23);
                    let player_chunk = (player_chunk_x, player_chunk_y, clamped_chunk_z);

                    if self.current_chunk != player_chunk {
                        self.current_chunk = player_chunk;
                        self.mesh_dirty = true;
                        
                        // OYUNCU YENİ CHUNKA GEÇTİĞİNDE ESKİ CHUNKLAR SİLİNİR, GPU'YA HEMEN BİLDİR!
                        self.urgent_gpu_upload = true;

                        let retention_radius_h = 8; // Yatay tutma yarıçapı
                        let retention_radius_v = 8; // Dikey tutma yarıçapı
                        let mut to_remove = Vec::new();
                        for &(cx, cy, cz) in self.mesh_cache.keys() {
                            if (cx - player_chunk_x).abs() > retention_radius_h
                                || (cy - player_chunk_y).abs() > retention_radius_h
                                || (cz - clamped_chunk_z).abs() > retention_radius_v
                            {
                                to_remove.push((cx, cy, cz));
                            }
                        }
                        for coords in to_remove {
                            self.remove_mesh(coords);
                        }
                        let chunks_to_unload: Vec<_> = self
                            .chunk_cache
                            .keys()
                            .copied()
                            .filter(|&(cx, cy, cz)| {
                                (cx - player_chunk_x).abs() > retention_radius_h
                                    || (cy - player_chunk_y).abs() > retention_radius_h
                                    || (cz - clamped_chunk_z).abs() > retention_radius_v
                            })
                            .collect();
                        for coords in chunks_to_unload {
                            self.unload_chunk_data(coords);
                        }
                        self.generating_chunks.retain(|&(cx, cy, cz)| {
                            (cx - player_chunk_x).abs() <= retention_radius_h
                                && (cy - player_chunk_y).abs() <= retention_radius_h
                                && (cz - clamped_chunk_z).abs() <= retention_radius_v
                        });
                        self.chunk_job_tokens
                            .retain(|coords, _| self.generating_chunks.contains(coords));
                    }

                    // İşçilere mesafe-sıralı dikey sütunları ata!
                    let spawn_budget = 8_usize; // Boğulmayı önlemek için frame başına 8 chunk

                    // Mesafe-bazlı öncelikli spawn: Oyuncuya yakın chunk'lar önce üretilir
                    let mut spawn_targets: Vec<(i32, i32, i32)> = Vec::new();
                    for dy in -7..=7 {
                        for dx in -7..=7 {
                            let target_x = player_chunk_x + dx;
                            let target_y = player_chunk_y + dy;
                            for target_z in -8..=23 {
                                if !self
                                    .chunk_cache
                                    .contains_key(&(target_x, target_y, target_z))
                                    && !self
                                        .generating_chunks
                                        .contains(&(target_x, target_y, target_z))
                                {
                                    spawn_targets.push((target_x, target_y, target_z));
                                }
                            }
                        }
                    }
                    // Oyuncuya en yakın chunk'ları önce sırala
                    spawn_targets.sort_by_key(|&(tx, ty, tz)| {
                        let dx = tx - player_chunk_x;
                        let dy = ty - player_chunk_y;
                        let dz = tz - clamped_chunk_z;
                        dx * dx + dy * dy + dz * dz
                    });

                    for (target_x, target_y, target_z) in
                        spawn_targets.into_iter().take(spawn_budget)
                    {
                        let coords = (target_x, target_y, target_z);
                        if self.restore_unloaded_chunk(coords) {
                            self.mesh_dirty = true;
                            let neighbors = [
                                (target_x - 1, target_y, target_z),
                                (target_x + 1, target_y, target_z),
                                (target_x, target_y - 1, target_z),
                                (target_x, target_y + 1, target_z),
                                (target_x, target_y, target_z - 1),
                                (target_x, target_y, target_z + 1),
                            ];
                            for neighbor in neighbors {
                                if self.mesh_cache.contains_key(&neighbor) {
                                    self.dirty_meshes.insert(neighbor);
                                    self.urgent_upload_chunks.insert(neighbor);
                                }
                            }
                            continue;
                        }
                        self.generating_chunks.insert(coords);
                        let token = self.next_chunk_job_token;
                        self.next_chunk_job_token = self.next_chunk_job_token.wrapping_add(1).max(1);
                        self.chunk_job_tokens.insert(coords, token);
                        let tx = self.chunk_sender.as_ref().unwrap().clone();
                        let chunk_seed = self.world_seed;
                        rayon::spawn(move || {
                            let data = worker_generate_chunk(target_x, target_y, target_z, chunk_seed);
                            let _ = tx.send(((target_x, target_y, target_z), token, data));
                        });
                    }

                    // === 3. MESH (AĞ) ÖRÜMÜ VE EKRAN KARTINA KOPYALAMA ===
                    let mut meshes_spawned_this_frame = 0;
                    let max_meshes_to_spawn = 4; // Her frame en fazla 4 mesh görevini arka plana at
                    let mut new_mesh_tasks_sent = false;

                    let mesh_z_min = (clamped_chunk_z - 4).max(-8);
                    let mesh_z_max = (clamped_chunk_z + 4).min(23);

                    for dy in -6..=6 {
                        for dx in -6..=6 {
                            let target_x = player_chunk_x + dx;
                            let target_y = player_chunk_y + dy;

                            for target_z in mesh_z_min..=mesh_z_max {
                                let coords = (target_x, target_y, target_z);
                                if self.chunk_cache.contains_key(&coords) {
                                    let is_missing = !self.mesh_cache.contains_key(&coords);
                                    let is_dirty = self.dirty_meshes.contains(&coords);

                                    if (is_missing || is_dirty)
                                        && !self.generating_meshes.contains(&coords)
                                    {
                                        if meshes_spawned_this_frame < max_meshes_to_spawn {
                                            self.dirty_meshes.remove(&coords);
                                            // Verileri arka plan işçisine kopyala
                                            let center = *self.chunk_cache.get(&coords).unwrap();
                                            let mut is_empty = true;
                                            for &d in &center {
                                                if d != 0 {
                                                    is_empty = false;
                                                    break;
                                                }
                                            }

                                            if is_empty {
                                                // Boşsa hemen boş mesh ekle
                                                self.mesh_cache.insert(
                                                    coords,
                                                    ChunkMesh {
                                                        vertices: Vec::new(),
                                                        indices: Vec::new(),
                                                        transparent_indices: Vec::new(),
                                                    },
                                                );
                                                if self.urgent_upload_chunks.contains(&coords) {
                                                    self.urgent_upload_chunks.remove(&coords);
                                                    self.urgent_gpu_upload = true;
                                                }
                                            } else {
                                                let nx = self
                                                    .chunk_cache
                                                    .get(&(target_x - 1, target_y, target_z))
                                                    .copied();
                                                let px = self
                                                    .chunk_cache
                                                    .get(&(target_x + 1, target_y, target_z))
                                                    .copied();
                                                let ny = self
                                                    .chunk_cache
                                                    .get(&(target_x, target_y - 1, target_z))
                                                    .copied();
                                                let py = self
                                                    .chunk_cache
                                                    .get(&(target_x, target_y + 1, target_z))
                                                    .copied();
                                                let nz = self
                                                    .chunk_cache
                                                    .get(&(target_x, target_y, target_z - 1))
                                                    .copied();
                                                let pz = self
                                                    .chunk_cache
                                                    .get(&(target_x, target_y, target_z + 1))
                                                    .copied();

                                                self.generating_meshes.insert(coords);
                                                let tx = self.mesh_sender.as_ref().unwrap().clone();

                                                // Açık sandık bu chunk'ta mı? Yerel koordinatını mesher'a geçir.
                                                let open_chest_local = self.chest_anim_pos.and_then(|(ocx, ocy, ocz)| {
                                                    if ocx.div_euclid(16) == target_x
                                                        && ocy.div_euclid(16) == target_y
                                                        && ocz.div_euclid(16) == target_z
                                                    {
                                                        Some((ocx.rem_euclid(16), ocy.rem_euclid(16), ocz.rem_euclid(16)))
                                                    } else {
                                                        None
                                                    }
                                                });

                                                // Animasyondaki kapının alt hücresi bu chunk'ta mı?
                                                // (statik mesh'te gizlenir, panel dinamik döner)
                                                let door_anim_local = self.door_anim_pos.and_then(|(dax, day, daz)| {
                                                    if dax.div_euclid(16) == target_x
                                                        && day.div_euclid(16) == target_y
                                                        && daz.div_euclid(16) == target_z
                                                    {
                                                        Some((dax.rem_euclid(16), day.rem_euclid(16), daz.rem_euclid(16)))
                                                    } else {
                                                        None
                                                    }
                                                });

                                                // Rayon ile tüm CPU çekirdeklerini kullan!
                                                rayon::spawn(move || {
                                                    let mesh = worker_build_chunk_mesh(
                                                        target_x, target_y, target_z, center, nx,
                                                        px, ny, py, nz, pz,
                                                        open_chest_local,
                                                        door_anim_local,
                                                    );
                                                    let _ = tx.send((coords, mesh));
                                                });
                                                meshes_spawned_this_frame += 1;
                                                new_mesh_tasks_sent = true;
                                            }
                                        } else {
                                            self.mesh_dirty = true; // Hepsini yapamadık, sonra devam et
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Sadece düzenleme yapıldıysa VEYA 500ms geçip tüm meshler bittiyse GPU'yu güncelle
                    let mut should_upload_to_gpu = false;

                    if self.urgent_gpu_upload {
                        should_upload_to_gpu = true;
                    } else if self.mesh_dirty && self.generating_meshes.is_empty() {
                        let ready = self.last_mesh_rebuild.map_or(true, |t| {
                            now.duration_since(t) >= Duration::from_millis(500)
                        });
                        if ready && !new_mesh_tasks_sent {
                            should_upload_to_gpu = true;
                        }
                    }

                    if should_upload_to_gpu {
                        let mut opaque_commands = Vec::new();
                        let mut transparent_commands_with_dist = Vec::new();

                        for dy in -6..=6 {
                            for dx in -6..=6 {
                                let target_x = player_chunk_x + dx;
                                let target_y = player_chunk_y + dy;
                                for target_z in mesh_z_min..=mesh_z_max {
                                    if let Some(alloc) =
                                        self.chunk_allocations.get(&(target_x, target_y, target_z))
                                    {
                                        if alloc.opaque_index_count > 0 {
                                            opaque_commands.push(vk::DrawIndexedIndirectCommand {
                                                index_count: alloc.opaque_index_count,
                                                instance_count: 1,
                                                first_index: alloc.index_offset,
                                                vertex_offset: alloc.vertex_offset as i32,
                                                first_instance: 0,
                                            });
                                        }
                                        if alloc.transparent_index_count > 0 {
                                            // Chunk merkezinin kameraya olan uzaklığının karesi (magnitude2)
                                            let chunk_center_x = target_x as f32 * 16.0 + 8.0;
                                            let chunk_center_y = target_y as f32 * 16.0 + 8.0;
                                            let chunk_center_z = target_z as f32 * 16.0 + 8.0;
                                            let dist_sq = (chunk_center_x - cam_pos.x).powi(2)
                                                + (chunk_center_y - cam_pos.y).powi(2)
                                                + (chunk_center_z - cam_pos.z).powi(2);

                                            transparent_commands_with_dist.push((
                                                vk::DrawIndexedIndirectCommand {
                                                    index_count: alloc.transparent_index_count,
                                                    instance_count: 1,
                                                    first_index: alloc.index_offset
                                                        + alloc.opaque_index_count,
                                                    vertex_offset: alloc.vertex_offset as i32,
                                                    first_instance: 0,
                                                },
                                                dist_sq,
                                            ));
                                        }
                                    }
                                }
                            }
                        }

                        // Uzaktan yakına doğru sırala (Back-to-Front). Büyük mesafe önce çizilecek.
                        transparent_commands_with_dist.sort_by(|a, b| {
                            b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)
                        });

                        let transparent_commands: Vec<_> = transparent_commands_with_dist
                            .into_iter()
                            .map(|(cmd, _)| cmd)
                            .collect();

                        let opaque_size = (opaque_commands.len()
                            * std::mem::size_of::<vk::DrawIndexedIndirectCommand>())
                            as u64;
                        let transparent_size = (transparent_commands.len()
                            * std::mem::size_of::<vk::DrawIndexedIndirectCommand>())
                            as u64;

                        if opaque_size > 0 {
                            let ptr = device
                                .map_memory(
                                    self.indirect_buffer_opaque_memory.unwrap(),
                                    0,
                                    opaque_size,
                                    vk::MemoryMapFlags::empty(),
                                )
                                .unwrap();
                            std::ptr::copy_nonoverlapping(
                                opaque_commands.as_ptr(),
                                ptr.cast(),
                                opaque_commands.len(),
                            );
                            device.unmap_memory(self.indirect_buffer_opaque_memory.unwrap());
                        }
                        if transparent_size > 0 {
                            let ptr = device
                                .map_memory(
                                    self.indirect_buffer_transparent_memory.unwrap(),
                                    0,
                                    transparent_size,
                                    vk::MemoryMapFlags::empty(),
                                )
                                .unwrap();
                            std::ptr::copy_nonoverlapping(
                                transparent_commands.as_ptr(),
                                ptr.cast(),
                                transparent_commands.len(),
                            );
                            device.unmap_memory(self.indirect_buffer_transparent_memory.unwrap());
                        }

                        // We repurpose these to store the DRAW COUNT
                        self.cached_opaque_index_count = opaque_commands.len() as u32;
                        self.cached_transparent_index_count = transparent_commands.len() as u32;

                        self.mesh_dirty = false;
                        self.urgent_gpu_upload = false;
                        self.last_mesh_rebuild = Some(now);
                    }

                    // === GERÇEK ZAMANLI HEDEFLEME (RAYCAST) ===
                    let mut hit_block = cgmath::Vector4::new(0.0, 0.0, 0.0, 0.0);

                    let mut map_x = cam_pos.x.floor() as i32;
                    let mut map_y = cam_pos.y.floor() as i32;
                    let mut map_z = cam_pos.z.floor() as i32;

                    let delta_dist_x = (1.0 / cam_front.x).abs();
                    let delta_dist_y = (1.0 / cam_front.y).abs();
                    let delta_dist_z = (1.0 / cam_front.z).abs();

                    let step_x: i32 = if cam_front.x < 0.0 { -1 } else { 1 };
                    let step_y: i32 = if cam_front.y < 0.0 { -1 } else { 1 };
                    let step_z: i32 = if cam_front.z < 0.0 { -1 } else { 1 };

                    let mut side_dist_x = if cam_front.x < 0.0 {
                        (cam_pos.x - map_x as f32) * delta_dist_x
                    } else {
                        ((map_x as f32 + 1.0) - cam_pos.x) * delta_dist_x
                    };
                    let mut side_dist_y = if cam_front.y < 0.0 {
                        (cam_pos.y - map_y as f32) * delta_dist_y
                    } else {
                        ((map_y as f32 + 1.0) - cam_pos.y) * delta_dist_y
                    };
                    let mut side_dist_z = if cam_front.z < 0.0 {
                        (cam_pos.z - map_z as f32) * delta_dist_z
                    } else {
                        ((map_z as f32 + 1.0) - cam_pos.z) * delta_dist_z
                    };

                    for _ in 0..10 {
                        // 10 blokluk (metre) menzil yeterli
                        if side_dist_x < side_dist_y && side_dist_x < side_dist_z {
                            side_dist_x += delta_dist_x;
                            map_x += step_x;
                        } else if side_dist_y < side_dist_x && side_dist_y < side_dist_z {
                            side_dist_y += delta_dist_y;
                            map_y += step_y;
                        } else {
                            side_dist_z += delta_dist_z;
                            map_z += step_z;
                        }

                        if map_z >= -128 && map_z < 384 {
                            let hit_chunk_x = (map_x as f32 / 16.0).floor() as i32;
                            let hit_chunk_y = (map_y as f32 / 16.0).floor() as i32;
                            let hit_chunk_z = (map_z as f32 / 16.0).floor() as i32;
                            let local_x = map_x.rem_euclid(16);
                            let local_y = map_y.rem_euclid(16);
                            let local_z = map_z.rem_euclid(16);

                            if let Some(chunk_data) =
                                self.chunk_cache
                                    .get_mut(&(hit_chunk_x, hit_chunk_y, hit_chunk_z))
                            {
                                let block_index = (local_z * 256) + (local_y * 16) + local_x;
                                let block_type = (chunk_data[block_index as usize] & 0xFF) as u32;
                                // Tüm suyu (durgun 6 + akan 100-106) atla → su altındaki katı bloğu hedefle
                                let is_water = block_type == 6 || (block_type >= 100 && block_type <= 106);
                                if block_type != 0 && !is_water {
                                    hit_block = cgmath::Vector4::new(
                                        map_x as f32,
                                        map_y as f32,
                                        map_z as f32,
                                        block_type as f32,
                                    );
                                    break;
                                }
                            }
                        }
                    }

                    if hit_block.w > 0.5 {
                        let hit_x = hit_block.x as i32;
                        let hit_y = hit_block.y as i32;
                        let hit_z = hit_block.z as i32;
                        
                        let hit_chunk_x = (hit_x as f32 / 16.0).floor() as i32;
                        let hit_chunk_y = (hit_y as f32 / 16.0).floor() as i32;
                        let hit_chunk_z = (hit_z as f32 / 16.0).floor() as i32;
                        
                        let local_x = hit_x.rem_euclid(16);
                        let local_y = hit_y.rem_euclid(16);
                        let local_z = hit_z.rem_euclid(16);
                        
                        let mut target_block_type = 0;
                        if let Some(chunk_data) = self.chunk_cache.get(&(hit_chunk_x, hit_chunk_y, hit_chunk_z)) {
                            let block_index = (local_z * 256) + (local_y * 16) + local_x;
                            target_block_type = (chunk_data[block_index as usize] & 0xFF) as u32;
                        }
                        
                        // Lonsdaleit (53) ve Lav (138) kırılamaz — creative dahil
                        // Su (6, akan su 100-106) da kırılamaz
                        let is_water_target = target_block_type == 6 || (target_block_type >= 100 && target_block_type <= 106);
                        if self.is_left_clicking && target_block_type != 0 && !is_water_target && target_block_type != 53 && target_block_type != 138 {
                            let tool_id = self.inventory.get_selected_block_id();
                            let current_hit_pos = (hit_x, hit_y, hit_z);
                            
                            if let Some(breaking) = self.breaking_pos {
                                if breaking == current_hit_pos {
                                    self.breaking_timer += delta_time;
                                    
                                    let hardness = get_block_hardness(target_block_type);
                                    let tool_mult = get_tool_speed_multiplier(tool_id, target_block_type);
                                    let delay = if self.game_mode == GameMode::Creative { 0.0 } else { hardness / tool_mult };
                                    
                                    if self.breaking_timer >= delay {
                                        if !(self.game_mode == GameMode::Creative && self.has_broken_this_click) {
                                            self.execute_block_break(hit_x, hit_y, hit_z, hit_chunk_x, hit_chunk_y, hit_chunk_z, local_x, local_y, local_z, target_block_type);
                                            self.has_broken_this_click = true;
                                        }
                                        self.breaking_pos = None;
                                        self.breaking_timer = 0.0;
                                    }
                                } else {
                                    self.breaking_pos = Some(current_hit_pos);
                                    self.breaking_timer = 0.0;
                                }
                            } else {
                                self.breaking_pos = Some(current_hit_pos);
                                self.breaking_timer = 0.0;
                            }
                        } else {
                            self.breaking_pos = None;
                            self.breaking_timer = 0.0;
                        }
                    } else {
                        self.breaking_pos = None;
                        self.breaking_timer = 0.0;
                    }

                    // === FIRIN SİMÜLASYONU (v0.2.2): sıcaklık/tutuşma/pişme ===
                    self.update_furnaces(delta_time);

                    // === DÜRBÜN (v0.2.4): FOV yumuşak yakınlaştırma ===
                    let fov_target = if self.inventory.get_selected_block_id() == 145 && self.is_right_holding {
                        30.0
                    } else {
                        90.0
                    };
                    self.fov_current += (fov_target - self.fov_current) * (delta_time * 10.0).min(1.0);

                    // === HARİTA KEŞFİ (v0.2.4): çevre chunk'ları renk koduyla işaretle ===
                    self.explore_timer += delta_time;
                    if self.explore_timer >= 0.5 {
                        self.explore_timer = 0.0;
                        if let Some(cp) = self.camera_pos {
                            let pcx = (cp.x / 16.0).floor() as i32;
                            let pcy = (cp.y / 16.0).floor() as i32;
                            let seed = self.world_seed;
                            for dy in -4..=4i32 {
                                for dx in -4..=4i32 {
                                    self.explored
                                        .entry((pcx + dx, pcy + dy))
                                        .or_insert_with(|| crate::world::terrain::map_color(seed, pcx + dx, pcy + dy));
                                }
                            }
                        }
                    }

                    // === GÜNDÜZ/GECE DÖNGÜSÜ ===
                    self.day_time += delta_time * (1.0 / 1800.0); // 30 Dakikada bir tam tur (1800 saniye)
                    if self.day_time > 1.0 {
                        self.day_time -= 1.0;
                        self.day_count += 1; // yeni gün → mevsim ilerler (v0.2.3)
                        let s = crate::game_state::Season::from_day(self.day_count);
                        println!("🌅 Gün {} — {} ({}. gün)", self.day_count + 1, s.name(), crate::game_state::Season::day_in_season(self.day_count));
                    }

                    // === BÜYÜME TICK'İ (v0.2.3): ekinler, meyve, toprak ıslaklığı ===
                    self.update_growth(delta_time);

                    let pi2 = std::f32::consts::PI * 2.0;
                    let angle = self.day_time * pi2;
                    let sun_dir = cgmath::Vector3::new(angle.cos(), 0.0, angle.sin());

                    // Gökyüzü renkleri
                    let day_color = cgmath::Vector3::new(0.4, 0.6, 1.0);
                    let sunset_color = cgmath::Vector3::new(0.8, 0.4, 0.2);
                    let night_color = cgmath::Vector3::new(0.01, 0.01, 0.05);

                    let mut sky_color = night_color;
                    let mut sun_intensity = 0.1;

                    if sun_dir.z > 0.1 {
                        // Gündüz
                        sky_color = day_color;
                        sun_intensity = 1.0;
                    } else if sun_dir.z > -0.1 {
                        // Gün doğumu / Gün batımı (Geçiş)
                        let t = (sun_dir.z + 0.1) / 0.2; // 0.0 to 1.0
                        sky_color = night_color + (sunset_color - night_color) * t;
                        if sun_dir.z > 0.0 {
                            sky_color =
                                sunset_color + (day_color - sunset_color) * (sun_dir.z / 0.1);
                        }
                        sun_intensity = 0.1 + 0.9 * t;
                    }

                    // UBO GUNCELLEMESI
                    let tick_rate = 1.0 / 64.0;
                    let alpha = self.physics_accumulator / tick_rate;
                    let mut render_cam_pos = if let (Some(prev), Some(curr)) = (self.prev_camera_pos, self.camera_pos) {
                        cgmath::Point3::new(
                            prev.x * (1.0 - alpha) + curr.x * alpha,
                            prev.y * (1.0 - alpha) + curr.y * alpha,
                            prev.z * (1.0 - alpha) + curr.z * alpha,
                        )
                    } else {
                        cam_pos
                    };
                    
                    if self.keys_down.contains(&KeyCode::ControlLeft) {
                        render_cam_pos.z -= 0.4; // Eğilirken kamera aşağı iner
                    }

                    // 3. şahıs: render gözünü oyuncunun arkasına kaydır (duvara girmeden)
                    let render_eye = if self.camera_mode == CameraMode::ThirdPerson {
                        let d = self.third_person_dist(render_cam_pos, cam_front);
                        render_cam_pos - cam_front * d
                    } else {
                        render_cam_pos
                    };

                    let ubo = UniformBufferObject {
                        model: Matrix4::from_scale(1.0),
                        view: Matrix4::look_at_rh(
                            render_eye,
                            render_eye + cam_front,
                            cam_up,
                        ),
                        proj: {
                            // FOV dürbünle daralır (v0.2.4)
                            let mut p = cgmath::perspective(
                                cgmath::Deg(self.fov_current),
                                current_extent.width as f32 / current_extent.height as f32,
                                0.01,
                                1000.0,
                            );
                            p[1][1] *= -1.0;
                            p
                        },
                        screen_res: cgmath::Vector4::new(
                            current_extent.width as f32,
                            current_extent.height as f32,
                            self.inventory.get_selected_block_id() as f32,
                            0.0,
                        ),
                        hit_block,
                        sky_color: cgmath::Vector4::new(sky_color.x, sky_color.y, sky_color.z, 1.0),
                        sun_intensity: cgmath::Vector4::new(
                            sun_intensity,
                            if self.breaking_timer > 0.0 {
                                let mut stage = -1.0;
                                if let Some((hx, hy, hz)) = self.breaking_pos {
                                    let chunk_x = (hx as f32 / 16.0).floor() as i32;
                                    let chunk_y = (hy as f32 / 16.0).floor() as i32;
                                    let chunk_z = (hz as f32 / 16.0).floor() as i32;
                                    let target_block = self.get_block_from_cache(chunk_x, chunk_y, chunk_z, hx.rem_euclid(16), hy.rem_euclid(16), hz.rem_euclid(16));
                                    
                                    if target_block != 0 {
                                        let h = get_block_hardness(target_block);
                                        let t = get_tool_speed_multiplier(self.inventory.get_selected_block_id(), target_block);
                                        let delay = if self.game_mode == GameMode::Creative { 0.0 } else { h / t };
                                        if delay > 0.0 {
                                            stage = ((self.breaking_timer / delay).min(1.0) * 6.0).floor().min(6.0);
                                        } else {
                                            stage = 6.0;
                                        }
                                    }
                                }
                                stage
                            } else {
                                -1.0
                            },
                            0.0, 0.0
                        ),
                        inventory_slots: {
                            let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 10];
                            for (i, slot) in self.inventory.slots.iter().enumerate() {
                                let is_selected = if i == self.inventory.selected_slot { 1.0 } else { 0.0 };
                                if let Some(item) = slot {
                                    arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, is_selected, crate::blocks::durability_fraction(item.block_id, item.data));
                                } else {
                                    arr[i] = cgmath::Vector4::new(0.0, 0.0, is_selected, -1.0);
                                }
                            }
                            arr
                        },
                        main_inventory: {
                            let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 30];
                            for (i, slot) in self.inventory.main.iter().enumerate() {
                                if let Some(item) = slot {
                                    arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data));
                                }
                            }
                            arr
                        },
                        crafting_area: {
                            let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 5];
                            for (i, slot) in self.inventory.crafting_mat.iter().enumerate() {
                                if let Some(item) = slot {
                                    arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data));
                                }
                            }
                            let options = self.inventory.get_craftable_options();
                            for i in 0..options.len().min(5) {
                                arr[i].z = options[i].0 as f32;
                            }
                            arr
                        },
                        mouse_item: {
                            if let Some(item) = self.inventory.dragged_item {
                                cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data))
                            } else {
                                cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0)
                            }
                        },
                        player_stats: cgmath::Vector4::new(
                            if self.game_mode == GameMode::Creative { -1.0 } else { self.player_state.health },
                            if self.game_mode == GameMode::Creative { -1.0 } else { self.player_state.oxygen },
                            if self.game_mode == GameMode::Creative { -1.0 } else { self.player_state.hunger },
                            if self.player_state.damage_cooldown > 0.0 { 1.0 } else { 0.0 }, // w -> is_flashing flag
                        ),
                        player_stats_2: cgmath::Vector4::new(
                            if self.game_mode == GameMode::Creative { -100.0 } else { self.player_state.body_temperature },
                            if self.open_chest_pos.is_some() { 1.0 } else { 0.0 }, // y = is_chest_open
                            if self.game_state == GameState::Playing { 0.0 } else if self.game_state == GameState::Loading { 3.0 } else { 1.0 }, // state_id
                            if self.inventory.is_open { 1.0 } else { 0.0 }, // is_inventory_open flag
                        ),
                        chest_inventory: {
                            let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 24];
                            if let Some(pos) = self.open_chest_pos {
                                if let Some(chest) = self.chest_inventories.get(&pos) {
                                    for (i, slot) in chest.iter().enumerate() {
                                        if i < 24 {
                                            if let Some(item) = slot {
                                                arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data));
                                            }
                                        }
                                    }
                                }
                            }
                            arr
                        },
                        armor_slots: {
                            let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 4];
                            for (i, slot) in self.inventory.armor.iter().enumerate() {
                                if let Some(item) = slot {
                                    arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data));
                                }
                            }
                            arr
                        },
                        furnace: self.furnace_ubo(),
                    };

                    // === METİN MOTORU (TEXT ENGINE) VERTEX OLUŞTURMA ===
                    if self.inventory.selected_slot != self.last_selected_slot {
                        self.last_selected_slot = self.inventory.selected_slot;
                        self.last_slot_change_time = Instant::now();
                    }

                    let mut text_vertices = Vec::new();
                    let ui_scale = ((current_extent.width as f32) / 600.0).floor().max(2.0);
                    let slot_size = 28.0 * ui_scale;
                    let hotbar_width = slot_size * 10.0;
                    let start_x = (current_extent.width as f32 - hotbar_width) / 2.0;
                    let start_y = current_extent.height as f32 - slot_size - 10.0 * ui_scale;

                    let push_char = |verts: &mut Vec<TextVertex>, c: char, x: f32, y: f32, size: f32, color: [f32; 4]| {
                        let mut c_int = c as u32;
                        if c_int > 255 {
                            match c {
                                'Ç' => c_int = 128, 'ç' => c_int = 129, 'Ğ' => c_int = 130, 'ğ' => c_int = 131,
                                'İ' => c_int = 132, 'ı' => c_int = 133, 'Ö' => c_int = 134, 'ö' => c_int = 135,
                                'Ş' => c_int = 136, 'ş' => c_int = 137, 'Ü' => c_int = 138, 'ü' => c_int = 139,
                                _ => c_int = 63,
                            }
                        }
                        
                        let u = (c_int % 16) as f32 * (32.0 / 512.0);
                        let v = (c_int / 16) as f32 * (32.0 / 512.0);
                        let uw = 32.0 / 512.0;
                        let vh = 32.0 / 512.0;
                        
                        let v0 = TextVertex { pos_uv: [x, y, u, v], color };
                        let v1 = TextVertex { pos_uv: [x + size, y, u + uw, v], color };
                        let v2 = TextVertex { pos_uv: [x, y + size, u, v + vh], color };
                        let v3 = TextVertex { pos_uv: [x + size, y + size, u + uw, v + vh], color };
                        
                        verts.push(v0); verts.push(v1); verts.push(v2);
                        verts.push(v2); verts.push(v1); verts.push(v3);
                    };

                    let push_string = |verts: &mut Vec<TextVertex>, s: &str, mut x: f32, y: f32, size: f32, color: [f32; 4]| {
                        for c in s.chars() {
                            push_char(verts, c, x, y, size, color);
                            x += size * 0.55;
                        }
                    };

                    // === HARİTA OVERLAY (v0.2.4): harita elde tutulunca kuşbakışı görünüm ===
                    // ('ÿ' = font atlasındaki solid beyaz hücre 255 → renkli kare piksel)
                    if self.game_state == GameState::Playing
                        && !self.inventory.is_open
                        && self.inventory.get_selected_block_id() == 146
                    {
                        if let Some(cp) = self.camera_pos {
                            let pcx = (cp.x / 16.0).floor() as i32;
                            let pcy = (cp.y / 16.0).floor() as i32;
                            let view = 12i32; // ±12 chunk → 25×25 hücre
                            let cell = 6.0 * ui_scale;
                            let mcx = current_extent.width as f32 / 2.0;
                            let mcy = current_extent.height as f32 / 2.0 - 20.0 * ui_scale;
                            let x0 = mcx - (view as f32 + 0.5) * cell;
                            let y0 = mcy - (view as f32 + 0.5) * cell;
                            for dy in -view..=view {
                                for dx in -view..=view {
                                    // Kuzey yukarı: ekran +y aşağı = dünya -y
                                    let key = (pcx + dx, pcy - dy);
                                    let color = match self.explored.get(&key) {
                                        Some(0) => [0.15, 0.32, 0.85, 0.92], // su
                                        Some(1) => [0.86, 0.78, 0.50, 0.92], // sahil
                                        Some(2) => [0.35, 0.68, 0.30, 0.92], // çayır
                                        Some(3) => [0.16, 0.45, 0.17, 0.92], // orman
                                        Some(4) => [0.87, 0.71, 0.34, 0.92], // çöl
                                        Some(5) => [0.80, 0.82, 0.85, 0.92], // dağ/kar
                                        Some(6) => [0.45, 0.12, 0.08, 0.95], // volkan
                                        Some(7) => [0.72, 0.15, 0.20, 0.92], // kızıl orman
                                        Some(_) => [0.62, 0.42, 0.58, 0.92], // mantar
                                        None => [0.05, 0.05, 0.08, 0.85],    // keşfedilmemiş
                                    };
                                    push_char(&mut text_vertices, 'ÿ', x0 + (dx + view) as f32 * cell, y0 + (dy + view) as f32 * cell, cell, color);
                                }
                            }
                            // Oyuncu işareti (merkez, kırmızı)
                            push_char(&mut text_vertices, 'ÿ', mcx - cell * 0.35, mcy - cell * 0.35, cell * 0.7, [1.0, 0.15, 0.1, 1.0]);
                        }
                    }

                    if self.game_state == GameState::Playing {
                        // === CO-OP HUD: isim etiketleri (avatar üstü) + sohbet ===
                        if self.net.is_some() {
                            let w = current_extent.width as f32;
                            let h = current_extent.height as f32;
                            let vp = ubo.proj * ubo.view;
                            // İsim etiketleri: uzak oyuncu kafasını ekrana projeksiyonla yansıt
                            for (id, rp) in &self.remote_players {
                                let name = self.player_names.get(id).map(|s| s.as_str()).unwrap_or("");
                                if name.is_empty() { continue; }
                                let dx = rp.x - render_eye.x;
                                let dy = rp.y - render_eye.y;
                                let dz = rp.z - render_eye.z;
                                let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                                if dist > 80.0 || dist < 0.3 { continue; }
                                let clip = vp * cgmath::Vector4::new(rp.x, rp.y, rp.z + 0.55, 1.0);
                                if clip.w <= 0.05 { continue; } // kamera arkası
                                let ndc_x = clip.x / clip.w;
                                let ndc_y = clip.y / clip.w;
                                if ndc_x < -1.1 || ndc_x > 1.1 || ndc_y < -1.1 || ndc_y > 1.1 { continue; }
                                let sx = (ndc_x * 0.5 + 0.5) * w;
                                let sy = (ndc_y * 0.5 + 0.5) * h;
                                let nsize = (300.0 / dist).clamp(10.0, 26.0);
                                let tw = name.chars().count() as f32 * nsize * 0.55;
                                push_string(&mut text_vertices, name, sx - tw / 2.0, sy - nsize * 1.6, nsize, [1.0, 1.0, 0.5, 1.0]);
                            }
                            // Sohbet: sol-altta son satırlar + (açıksa) giriş satırı
                            let cs = 13.0 * ui_scale;
                            let lh = cs + 3.0;
                            let input_y = h - 70.0 * ui_scale;
                            let show = 7usize;
                            let start = self.chat_log.len().saturating_sub(show);
                            let shown = &self.chat_log[start..];
                            for (i, (line, ttl)) in shown.iter().enumerate() {
                                let y = input_y - (shown.len() as f32 - i as f32) * lh;
                                let alpha = ttl.min(1.0); // son 1 sn'de yumuşak sol
                                push_string(&mut text_vertices, line, 10.0 * ui_scale, y, cs, [0.95, 0.95, 0.95, alpha]);
                            }
                            if self.chat_open {
                                let prompt = format!("> {}_", self.input_buffer);
                                push_string(&mut text_vertices, &prompt, 10.0 * ui_scale, input_y, cs, [0.6, 1.0, 0.6, 1.0]);
                            }
                        }

                        if let Some(hud) = self.automation_hud() {
                            let size = 10.0 * ui_scale;
                            let line_height = size * 1.15;
                            let mut y =
                                current_extent.height as f32 * 0.5 + 34.0 * ui_scale;
                            for (index, line) in hud.lines.iter().enumerate() {
                                let width = line.chars().count() as f32 * size * 0.55;
                                let x = (current_extent.width as f32 - width) * 0.5;
                                let color = if index == 0 {
                                    if hud.running {
                                        [0.55, 1.0, 0.55, 0.96]
                                    } else {
                                        [1.0, 0.72, 0.38, 0.96]
                                    }
                                } else {
                                    [0.92, 0.92, 0.92, 0.92]
                                };
                                push_string(
                                    &mut text_vertices,
                                    line,
                                    x,
                                    y,
                                    size,
                                    color,
                                );
                                y += line_height;
                            }
                        }

                        // Envanterdeki eşya sayılarını (count) yaz
                        let text_size = 10.0 * ui_scale;
                        
                        let _draw_count = |_verts: &mut Vec<TextVertex>, count: u32, slot_x: f32, slot_y: f32| {
                            if count > 1 {
                                let text = format!("{}", count);
                                let text_width = text.chars().count() as f32 * text_size * 0.55;
                                let _text_x = slot_x + slot_size - text_width - 2.0 * ui_scale;
                                let _text_y = slot_y + slot_size - text_size - 2.0 * ui_scale; // Sağ alt köşe
                                // push_string cannot be captured directly if mutably borrowing verts, so we inline it
                                // Actually, let's just use push_string (which we will redefine outside or just inline the logic here)
                            }
                        };
                        
                        // We will inline the logic since push_string takes &mut Vec<TextVertex>
                        let _draw_item_count = |_verts: &mut Vec<TextVertex>, count: u32, slot_x: f32, slot_y: f32| {
                            if count > 1 {
                                let text = format!("{}", count);
                                let text_width = text.chars().count() as f32 * text_size * 0.55;
                                let _cx = slot_x + slot_size - text_width - 2.0 * ui_scale;
                                let _cy = slot_y + slot_size - text_size - 2.0 * ui_scale;
                                for _c in text.chars() {
                                    // Inline push_char logic here? No, push_string is available
                                    // But push_string is defined above, we can just call it
                                }
                            }
                        };

                        // Let's just use a macro or inline loop for counts
                        // Hotbar
                        for (i, slot) in self.inventory.slots.iter().enumerate() {
                            if let Some(item) = slot {
                                if item.count > 1 {
                                    let text = format!("{}", item.count);
                                    let text_width = text.chars().count() as f32 * text_size * 0.55;
                                    let slot_x = start_x + (i as f32) * slot_size;
                                    let text_x = slot_x + slot_size - text_width - 2.0 * ui_scale;
                                    let text_y = start_y + slot_size - text_size - 2.0 * ui_scale;
                                    push_string(&mut text_vertices, &text, text_x, text_y, text_size, [0.75, 0.75, 0.75, 1.0]);
                                }
                            }
                        }

                        if self.inventory.is_open {
                            let cx = current_extent.width as f32 / 2.0;
                            let cy = current_extent.height as f32 / 2.0;
                            
                            // Left Main
                            let left_start_x = cx - 8.0 * slot_size;
                            let main_start_y = cy - 1.5 * slot_size;
                            for row in 0..3 {
                                for col in 0..5 {
                                    if let Some(item) = self.inventory.main[row * 5 + col] {
                                        if item.count > 1 {
                                            let text = format!("{}", item.count);
                                            let text_width = text.chars().count() as f32 * text_size * 0.55;
                                            let slot_x = left_start_x + col as f32 * slot_size;
                                            let slot_y = main_start_y + row as f32 * slot_size;
                                            push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, slot_y + slot_size - text_size - 2.0 * ui_scale, text_size, [0.75, 0.75, 0.75, 1.0]);
                                        }
                                    }
                                }
                            }
                            
                            // Right Main
                            let right_start_x = cx + 3.0 * slot_size;
                            for row in 0..3 {
                                for col in 0..5 {
                                    if let Some(item) = self.inventory.main[15 + row * 5 + col] {
                                        if item.count > 1 {
                                            let text = format!("{}", item.count);
                                            let text_width = text.chars().count() as f32 * text_size * 0.55;
                                            let slot_x = right_start_x + col as f32 * slot_size;
                                            let slot_y = main_start_y + row as f32 * slot_size;
                                            push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, slot_y + slot_size - text_size - 2.0 * ui_scale, text_size, [0.75, 0.75, 0.75, 1.0]);
                                        }
                                    }
                                }
                            }
                            
                            // Crafting Mat
                            let mat_start_x = cx - 2.5 * slot_size;
                            let mat_y = cy - slot_size / 2.0;
                            for i in 0..5 {
                                if let Some(item) = self.inventory.crafting_mat[i] {
                                    if item.count > 1 {
                                        let text = format!("{}", item.count);
                                        let text_width = text.chars().count() as f32 * text_size * 0.55;
                                        let slot_x = mat_start_x + i as f32 * slot_size;
                                        push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, mat_y + slot_size - text_size - 2.0 * ui_scale, text_size, [0.75, 0.75, 0.75, 1.0]);
                                    }
                                }
                            }

                            // Cursor Item Text
                            if let Some(item) = self.inventory.dragged_item {
                                if item.count > 1 {
                                    let text = format!("{}", item.count);
                                    let text_width = text.chars().count() as f32 * text_size * 0.55;
                                    let slot_x = self.mouse_pos.0 as f32 - slot_size / 2.0;
                                    let slot_y = self.mouse_pos.1 as f32 - slot_size / 2.0;
                                    push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, slot_y + slot_size - text_size - 2.0 * ui_scale, text_size, [1.0, 1.0, 0.5, 1.0]);
                                }
                            }
                        }

                        // Seçili bloğun adını yaz (3 saniye sonra kaybolsun)
                        let selected_block_id = self.inventory.get_selected_block_id();
                        let elapsed_time = self.last_slot_change_time.elapsed().as_secs_f32();
                        
                        if selected_block_id > 0 && elapsed_time < 3.0 {
                            let name = crate::blocks::def(selected_block_id).name;
                            
                            let size = 16.0 * ui_scale;
                            let text_width = name.chars().count() as f32 * size * 0.55;
                            let cx = (current_extent.width as f32 - text_width) / 2.0;
                            let cy = start_y - size - 35.0 * ui_scale; 
                            
                            let alpha = if elapsed_time > 2.0 { 3.0 - elapsed_time } else { 1.0 };
                            push_string(&mut text_vertices, name, cx, cy, size, [0.75, 0.75, 0.75, alpha]);
                        }
                    } else if self.game_state == GameState::Loading {
                        let cx = current_extent.width as f32 / 2.0;
                        let cy = current_extent.height as f32 / 2.0;
                        push_string(&mut text_vertices, "Dunya Yukleniyor...", cx, cy, 32.0, [1.0, 1.0, 1.0, 1.0]);
                    } else if self.game_state == GameState::MainMenu {
                        let cx = current_extent.width as f32 / 2.0;
                        let cy = current_extent.height as f32 / 2.0;
                        let size = 24.0 * ui_scale;
                        
                        let title = "PROJECT M - Alpha v0.2.3";
                        let title_size = size * 1.15; // ekrana sığsın
                        let title_w = title.chars().count() as f32 * title_size * 0.55;
                        push_string(&mut text_vertices, title, cx - title_w / 2.0, cy - 100.0 * ui_scale, title_size, [1.0, 0.2, 0.2, 1.0]);

                        let btn1 = "[ TEK OYUNCULU ]";
                        push_string(&mut text_vertices, btn1, cx - (btn1.chars().count() as f32 * size * 0.55) / 2.0, cy - 20.0 * ui_scale, size, [1.0, 1.0, 1.0, 1.0]);
                        
                        let btn2 = "[ COK OYUNCU - KATIL ]";
                        push_string(&mut text_vertices, btn2, cx - (btn2.chars().count() as f32 * size * 0.55) / 2.0, cy + 30.0 * ui_scale, size, [0.4, 0.8, 1.0, 1.0]);

                        let btn3 = format!("[ ISIM: {} ]", self.nickname);
                        push_string(&mut text_vertices, &btn3, cx - (btn3.chars().count() as f32 * size * 0.55) / 2.0, cy + 80.0 * ui_scale, size, [1.0, 0.85, 0.4, 1.0]);

                        let btn4 = "[ OYUNDAN CIK ]";
                        push_string(&mut text_vertices, btn4, cx - (btn4.chars().count() as f32 * size * 0.55) / 2.0, cy + 130.0 * ui_scale, size, [1.0, 1.0, 1.0, 1.0]);

                    } else if self.game_state == GameState::WorldSelect {
                        let cx = current_extent.width as f32 / 2.0;
                        let size = 16.0 * ui_scale;
                        let mut cy = 50.0 * ui_scale;
                        
                        let title = "DUNYALAR";
                        push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
                        cy += 60.0 * ui_scale;
                        
                        for (i, w) in self.worlds_list.iter().enumerate() {
                            let mut color = [0.8, 0.8, 0.8, 1.0];
                            if i == self.menu_selection { color = [1.0, 1.0, 0.2, 1.0]; }
                            let text = format!("{} ({:?})", w.name, w.mode);
                            push_string(&mut text_vertices, &text, cx - (text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, color);
                            cy += 30.0 * ui_scale;
                        }
                        
                        cy += 20.0 * ui_scale;
                        if self.worlds_list.is_empty() {
                            let text = "Hic dunya yok!";
                            push_string(&mut text_vertices, text, cx - (text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.5, 0.5, 0.5, 1.0]);
                            cy += 30.0 * ui_scale;
                        } else {
                            let btn_load = "[ SECILENI YUKLE ]";
                            push_string(&mut text_vertices, btn_load, cx - (btn_load.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.4, 1.0, 0.4, 1.0]);
                            cy += 30.0 * ui_scale;
                            let btn_del = "[ SECILENI SIL ]";
                            push_string(&mut text_vertices, btn_del, cx - (btn_del.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 0.4, 0.4, 1.0]);
                            cy += 30.0 * ui_scale;
                        }
                        
                        cy += 20.0 * ui_scale;
                        let btn_new = "[ YENI DUNYA OLUSTUR ]";
                        push_string(&mut text_vertices, btn_new, cx - (btn_new.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 1.0, 1.0]);
                        cy += 30.0 * ui_scale;
                        let btn_back = "[ GERI ]";
                        push_string(&mut text_vertices, btn_back, cx - (btn_back.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 1.0, 1.0]);

                    } else if self.game_state == GameState::WorldCreate {
                        let cx = current_extent.width as f32 / 2.0;
                        let size = 16.0 * ui_scale;
                        let mut cy = 100.0 * ui_scale;
                        
                        let title = "YENI DUNYA OLUSTUR";
                        push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
                        cy += 80.0 * ui_scale;
                        
                        let input_text = format!("DUNYA ADI: {}", self.input_buffer);
                        push_string(&mut text_vertices, &input_text, cx - (input_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 0.2, 1.0]);
                        cy += 60.0 * ui_scale;
                        
                        let mode_str = match self.game_mode { GameMode::Survival => "HAYATTA KALMA", GameMode::Creative => "YARATICILIK" };
                        let mode_text = format!("[ MOD: {} ]", mode_str);
                        push_string(&mut text_vertices, &mode_text, cx - (mode_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.4, 0.8, 1.0, 1.0]);
                        cy += 60.0 * ui_scale;
                        
                        let btn_create = "[ OLUSTUR VE BASLA ]";
                        push_string(&mut text_vertices, btn_create, cx - (btn_create.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.4, 1.0, 0.4, 1.0]);
                        cy += 40.0 * ui_scale;
                        let btn_back = "[ IPTAL ]";
                        push_string(&mut text_vertices, btn_back, cx - (btn_back.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 1.0, 1.0]);
                    } else if self.game_state == GameState::JoinInput {
                        let cx = current_extent.width as f32 / 2.0;
                        let size = 16.0 * ui_scale;
                        let mut cy = 120.0 * ui_scale;
                        let title = "COK OYUNCUYA KATIL (LAN)";
                        push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
                        cy += 70.0 * ui_scale;
                        let input_text = format!("IP: {}", self.input_buffer);
                        push_string(&mut text_vertices, &input_text, cx - (input_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 0.2, 1.0]);
                        cy += 50.0 * ui_scale;
                        let hint1 = "Host'un ayni agdaki IP'sini yaz (orn. 192.168.1.5)";
                        push_string(&mut text_vertices, hint1, cx - (hint1.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.6, 0.8, 0.6, 1.0]);
                        cy += 30.0 * ui_scale;
                        let hint2 = "Host bu IP'yi DUNYAYI PAYLAS ekraninda gorur";
                        push_string(&mut text_vertices, hint2, cx - (hint2.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.55, 0.7, 0.9, 1.0]);
                        cy += 30.0 * ui_scale;
                        let hint = "ENTER = baglan    ESC = geri";
                        push_string(&mut text_vertices, hint, cx - (hint.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.6, 0.6, 0.6, 1.0]);
                    } else if self.game_state == GameState::NicknameInput {
                        let cx = current_extent.width as f32 / 2.0;
                        let size = 16.0 * ui_scale;
                        let mut cy = 140.0 * ui_scale;
                        let title = "OYUNCU ADI";
                        push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
                        cy += 80.0 * ui_scale;
                        let input_text = format!("AD: {}", self.input_buffer);
                        push_string(&mut text_vertices, &input_text, cx - (input_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 0.2, 1.0]);
                        cy += 60.0 * ui_scale;
                        let hint = "ENTER = kaydet    ESC = iptal";
                        push_string(&mut text_vertices, hint, cx - (hint.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.6, 0.6, 0.6, 1.0]);
                    } else if self.game_state == GameState::PauseMenu {
                        let cx = current_extent.width as f32 / 2.0;
                        let cy = current_extent.height as f32 / 2.0;
                        let size = 24.0 * ui_scale;
                        
                        let title = "DURAKLATILDI";
                        push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy - 100.0 * ui_scale, size * 1.5, [1.0, 1.0, 1.0, 1.0]);

                        let btn1 = "[ OYUNA DON ]";
                        push_string(&mut text_vertices, btn1, cx - (btn1.chars().count() as f32 * size * 0.55) / 2.0, cy - 20.0 * ui_scale, size, [0.4, 1.0, 0.4, 1.0]);

                        // Co-op DÜNYA PAYLAŞ butonu (LAN host). Aktifken durum etiketine döner;
                        // paylaşılacak LAN adresi butonların altında ayrı satırda gösterilir.
                        let is_hosting = self.net.as_ref().map_or(false, |n| n.is_host);
                        let lan_text = if is_hosting { "[ COK OYUNCU ACIK (LAN) ]" } else { "[ DUNYAYI PAYLAS (LAN) ]" };
                        let lan_color = if self.net.is_some() { [0.4, 0.8, 1.0, 1.0] } else { [1.0, 1.0, 0.4, 1.0] };
                        push_string(&mut text_vertices, lan_text, cx - (lan_text.chars().count() as f32 * size * 0.55) / 2.0, cy + 10.0 * ui_scale, size, lan_color);

                        let btn2 = "[ KAYDET VE MENUYE DON ]";
                        push_string(&mut text_vertices, btn2, cx - (btn2.chars().count() as f32 * size * 0.55) / 2.0, cy + 40.0 * ui_scale, size, [1.0, 0.4, 0.4, 1.0]);

                        // Host isek: arkadaşların KATIL ekranına yazacağı LAN adresini buton
                        // bloğunun ALTINDA göster (aynı ağ = sunucusuz, sıfır kurulum).
                        if is_hosting {
                            let small = size * 0.62;
                            let mut iy = cy + 80.0 * ui_scale;
                            let head = "AYNI AGDAKI ARKADASIN KATIL EKRANINA YAZSIN:";
                            push_string(&mut text_vertices, head, cx - (head.chars().count() as f32 * small * 0.55) / 2.0, iy, small, [0.85, 0.85, 0.85, 1.0]);
                            iy += 28.0 * ui_scale;
                            let addr = match &self.coop_lan_ip {
                                Some(ip) => format!("{ip}"),
                                None => "(IP bulunamadi - ipconfig ile bak)".to_string(),
                            };
                            let addr_col = if self.coop_lan_ip.is_some() { [0.6, 1.0, 0.7, 1.0] } else { [1.0, 0.7, 0.5, 1.0] };
                            push_string(&mut text_vertices, &addr, cx - (addr.chars().count() as f32 * size * 0.55) / 2.0, iy, size, addr_col);
                        }
                    }

                    // Dinamik Text Buffer'a Kopyala (kapasite kıskacı: 16384 vertex)
                    text_vertices.truncate(16384);
                    let text_vertex_count = text_vertices.len();
                    if text_vertex_count > 0 {
                        let size = (text_vertex_count * std::mem::size_of::<TextVertex>()) as u64;
                        let data_ptr = device.map_memory(self.text_vertex_buffers_memory[image_index as usize], 0, size, vk::MemoryMapFlags::empty()).unwrap();
                        std::ptr::copy_nonoverlapping(text_vertices.as_ptr(), data_ptr.cast(), text_vertices.len());
                        device.unmap_memory(self.text_vertex_buffers_memory[image_index as usize]);
                    }

                    // === GÜNEŞ MESH'İNİ GÜNCELLE (BILLBOARD) ===
                    let cam_right = cam_front.cross(cam_up).normalize();
                    let cam_up_actual = cam_right.cross(cam_front).normalize();
                    let sun_dist = 400.0;
                    let sun_size = 20.0;
                    let sun_center = render_cam_pos + sun_dir * sun_dist;

                    let p1 = sun_center + (cam_right + cam_up_actual) * sun_size;
                    let p2 = sun_center + (cam_right - cam_up_actual) * sun_size;
                    let p3 = sun_center + (-cam_right - cam_up_actual) * sun_size;
                    let p4 = sun_center + (-cam_right + cam_up_actual) * sun_size;

                    let sun_vertices = [
                        Vertex {
                            pos: [p1.x, p1.y, p1.z],
                            tex_coord: [0.0, 0.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p3.x, p3.y, p3.z],
                            tex_coord: [1.0, 1.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p2.x, p2.y, p2.z],
                            tex_coord: [1.0, 0.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p3.x, p3.y, p3.z],
                            tex_coord: [1.0, 1.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p1.x, p1.y, p1.z],
                            tex_coord: [0.0, 0.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p4.x, p4.y, p4.z],
                            tex_coord: [0.0, 1.0],
                            light: -1.0,
                        },
                    ];

                    let sun_v_size = (6 * std::mem::size_of::<Vertex>()) as u64;
                    let sun_ptr = device
                        .map_memory(
                            self.sun_vertex_buffer_memory.unwrap(),
                            0,
                            sun_v_size,
                            vk::MemoryMapFlags::empty(),
                        )
                        .unwrap();
                    std::ptr::copy_nonoverlapping(sun_vertices.as_ptr(), sun_ptr.cast(), 6);
                    device.unmap_memory(self.sun_vertex_buffer_memory.unwrap());

                    // === DÜŞEN BLOK (COLLAPSE) MESH'İNİ GÜNCELLE ===
                    {
                        let (mut c_verts, mut c_indices) = self.build_collapse_mesh();
                        // Sandık kapak animasyonunu da aynı dinamik buffer'a ekle (indeksleri kaydır)
                        let (ch_verts, ch_indices) = self.build_chest_anim_mesh();
                        if !ch_verts.is_empty() {
                            let base = c_verts.len() as u32;
                            c_verts.extend_from_slice(&ch_verts);
                            for idx in &ch_indices { c_indices.push(base + idx); }
                        }
                        // Dönen kapı panelini de ekle (v0.2.2)
                        let (dr_verts2, dr_indices2) = self.build_door_anim_mesh();
                        if !dr_verts2.is_empty() {
                            let base = c_verts.len() as u32;
                            c_verts.extend_from_slice(&dr_verts2);
                            for idx in &dr_indices2 { c_indices.push(base + idx); }
                        }
                        // Yere düşen eşyaları (billboard) da ekle
                        let (dr_verts, dr_indices) = self.build_dropped_items_mesh(cam_right, cam_up_actual);
                        if !dr_verts.is_empty() {
                            let base = c_verts.len() as u32;
                            c_verts.extend_from_slice(&dr_verts);
                            for idx in &dr_indices { c_indices.push(base + idx); }
                        }
                        const MAX_V: usize = 65_536;
                        const MAX_I: usize = 98_304;
                        let (shaft_verts, shaft_indices) = self.build_mechanical_mesh(
                            [render_cam_pos.x, render_cam_pos.y, render_cam_pos.z],
                            MAX_V.saturating_sub(c_verts.len()),
                            MAX_I.saturating_sub(c_indices.len()),
                        );
                        if !shaft_verts.is_empty() {
                            let base = c_verts.len() as u32;
                            c_verts.extend_from_slice(&shaft_verts);
                            c_indices.extend(shaft_indices.into_iter().map(|index| base + index));
                        }
                        // (Varlıklar artık model pipeline'ında çiziliyor — build_entity_models_mesh)
                        // Buffer kapasitesini aşma (güvenlik kıskacı)
                        if c_verts.len() > MAX_V { c_verts.truncate(MAX_V); }
                        c_indices.retain(|&index| (index as usize) < c_verts.len());
                        if c_indices.len() > MAX_I { c_indices.truncate(MAX_I); }
                        c_indices.truncate(c_indices.len() - c_indices.len() % 3);
                        self.collapse_index_count = c_indices.len() as u32;
                        if !c_indices.is_empty() {
                            let v_size = (c_verts.len() * std::mem::size_of::<Vertex>()) as u64;
                            let v_ptr = device
                                .map_memory(self.collapse_vertex_buffer_memory.unwrap(), 0, v_size, vk::MemoryMapFlags::empty())
                                .unwrap();
                            std::ptr::copy_nonoverlapping(c_verts.as_ptr(), v_ptr.cast(), c_verts.len());
                            device.unmap_memory(self.collapse_vertex_buffer_memory.unwrap());

                            let i_size = (c_indices.len() * std::mem::size_of::<u32>()) as u64;
                            let i_ptr = device
                                .map_memory(self.collapse_index_buffer_memory.unwrap(), 0, i_size, vk::MemoryMapFlags::empty())
                                .unwrap();
                            std::ptr::copy_nonoverlapping(c_indices.as_ptr(), i_ptr.cast(), c_indices.len());
                            device.unmap_memory(self.collapse_index_buffer_memory.unwrap());
                        }
                    }

                    // === MODEL MESH'İNİ GÜNCELLE — v0.3.0 (kutu-yaratıklar + oyuncu) ===
                    if self.game_state == GameState::Playing {
                        self.update_body_yaw(delta_time); // gövde yaw'ı (her kare, kelepçeli)
                        let (mut m_verts, mut m_indices) = self.build_entity_models_mesh();
                        // Oyuncu modeli (kamera moduna göre)
                        match self.camera_mode {
                            CameraMode::FirstPerson => {}
                            CameraMode::FirstPersonBody => {
                                self.append_player_model(render_cam_pos, true, &mut m_verts, &mut m_indices)
                            }
                            CameraMode::ThirdPerson => {
                                self.append_player_model(render_cam_pos, false, &mut m_verts, &mut m_indices)
                            }
                        }
                        self.model_index_count = m_indices.len() as u32;
                        if !m_indices.is_empty() {
                            let v_size = (m_verts.len() * std::mem::size_of::<Vertex>()) as u64;
                            let v_ptr = device
                                .map_memory(self.model_vertex_buffer_memory.unwrap(), 0, v_size, vk::MemoryMapFlags::empty())
                                .unwrap();
                            std::ptr::copy_nonoverlapping(m_verts.as_ptr(), v_ptr.cast(), m_verts.len());
                            device.unmap_memory(self.model_vertex_buffer_memory.unwrap());

                            let i_size = (m_indices.len() * std::mem::size_of::<u32>()) as u64;
                            let i_ptr = device
                                .map_memory(self.model_index_buffer_memory.unwrap(), 0, i_size, vk::MemoryMapFlags::empty())
                                .unwrap();
                            std::ptr::copy_nonoverlapping(m_indices.as_ptr(), i_ptr.cast(), m_indices.len());
                            device.unmap_memory(self.model_index_buffer_memory.unwrap());
                        }
                    } else {
                        self.model_index_count = 0;
                    }

                    // Hesaplanan matrisi RAM'e yaz
                    let ubo_size = std::mem::size_of::<UniformBufferObject>() as u64;
                    let data_ptr = device
                        .map_memory(
                            self.uniform_buffers_memory[image_index as usize],
                            0,
                            ubo_size,
                            vk::MemoryMapFlags::empty(),
                        )
                        .unwrap();
                    std::ptr::copy_nonoverlapping(&ubo, data_ptr.cast(), 1);
                    device.unmap_memory(self.uniform_buffers_memory[image_index as usize]);
                    // ====================================================================================

                    // 3. Geçen kareden kalan komut defterini siliyoruz ve yeni kayıt için açıyoruz
                    device
                        .reset_command_buffer(command_buffer, vk::CommandBufferResetFlags::empty())
                        .unwrap();
                    let begin_info = vk::CommandBufferBeginInfo::default();
                    device
                        .begin_command_buffer(command_buffer, &begin_info)
                        .unwrap();

                    // 4. Render Pass Taslağını Başlat
                    let clear_values = [
                        vk::ClearValue {
                            color: vk::ClearColorValue {
                                float32: [sky_color.x, sky_color.y, sky_color.z, 1.0],
                            },
                        },
                        // YENİ: Z-Buffer'ı en uzak mesafe (1.0) ile temizle
                        vk::ClearValue {
                            depth_stencil: vk::ClearDepthStencilValue {
                                depth: 1.0,
                                stencil: 0,
                            },
                        },
                    ];
                    let render_area = vk::Rect2D {
                        offset: vk::Offset2D { x: 0, y: 0 },
                        extent: self.swapchain_extent.unwrap(),
                    };
                    let render_pass_begin_info = vk::RenderPassBeginInfo::default()
                        .render_pass(self.render_pass.unwrap())
                        .framebuffer(self.framebuffers[image_index as usize])
                        .render_area(render_area)
                        .clear_values(&clear_values);

                    device.cmd_begin_render_pass(
                        command_buffer,
                        &render_pass_begin_info,
                        vk::SubpassContents::INLINE,
                    );

                    // YENİ: Dinamik Viewport ve Scissor Ayarla
                    let viewport = vk::Viewport {
                        x: 0.0,
                        y: 0.0,
                        width: current_extent.width as f32,
                        height: current_extent.height as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    };
                    device.cmd_set_viewport(command_buffer, 0, &[viewport]);

                    let scissor = vk::Rect2D {
                        offset: vk::Offset2D { x: 0, y: 0 },
                        extent: current_extent,
                    };
                    device.cmd_set_scissor(command_buffer, 0, &[scissor]);

                    // 5. BORU HATTINI VE BUFFER'LARI BAĞLA

                    device.cmd_bind_vertex_buffers(
                        command_buffer,
                        0,
                        &[self.vertex_megabuffer.unwrap()],
                        &[0],
                    );
                    // DIKKAT: Indekslerimiz artik devasa oldugu icin UINT16 degil UINT32 kullaniliyor
                    device.cmd_bind_index_buffer(
                        command_buffer,
                        self.index_megabuffer.unwrap(),
                        0,
                        vk::IndexType::UINT32,
                    );

                    // UBO setlerini bağla!
                    device.cmd_bind_descriptor_sets(
                        command_buffer,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline_layout.unwrap(),
                        0,
                        &[self.descriptor_sets[image_index as usize]],
                        &[],
                    );

                    // 1. OPAQUE PASS
                    if self.game_state != GameState::Loading {
                    if self.cached_opaque_index_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.opaque_pipeline.unwrap(),
                        );
                        device.cmd_draw_indexed_indirect(
                            command_buffer,
                            self.indirect_buffer_opaque.unwrap(),
                            0,
                            self.cached_opaque_index_count, // Here cached_count is actually draw_count
                            std::mem::size_of::<vk::DrawIndexedIndirectCommand>() as u32,
                        );
                    }
                    }

                    // 1.5 DÜŞEN BLOK (COLLAPSE) PASS — opak; kendi dinamik buffer'ından çizilir
                    if self.game_state != GameState::Loading && self.collapse_index_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.opaque_pipeline.unwrap(),
                        );
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.collapse_vertex_buffer.unwrap()],
                            &[0],
                        );
                        device.cmd_bind_index_buffer(
                            command_buffer,
                            self.collapse_index_buffer.unwrap(),
                            0,
                            vk::IndexType::UINT32,
                        );
                        device.cmd_draw_indexed(command_buffer, self.collapse_index_count, 1, 0, 0, 0);

                        // Transparent pass yine megabuffer'ı kullanır; ana vertex+index buffer'larını geri bağla
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.vertex_megabuffer.unwrap()],
                            &[0],
                        );
                        device.cmd_bind_index_buffer(
                            command_buffer,
                            self.index_megabuffer.unwrap(),
                            0,
                            vk::IndexType::UINT32,
                        );
                    }

                    // 1.6 MODEL PASS — kutu-yaratık/oyuncu; skin (binding 3) + model_pipeline
                    if self.game_state != GameState::Loading && self.model_index_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.model_pipeline.unwrap(),
                        );
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.model_vertex_buffer.unwrap()],
                            &[0],
                        );
                        device.cmd_bind_index_buffer(
                            command_buffer,
                            self.model_index_buffer.unwrap(),
                            0,
                            vk::IndexType::UINT32,
                        );
                        device.cmd_draw_indexed(command_buffer, self.model_index_count, 1, 0, 0, 0);

                        // Megabuffer'ları geri bağla (sonraki pass'ler için)
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.vertex_megabuffer.unwrap()],
                            &[0],
                        );
                        device.cmd_bind_index_buffer(
                            command_buffer,
                            self.index_megabuffer.unwrap(),
                            0,
                            vk::IndexType::UINT32,
                        );
                    }

                    // 2. TRANSPARENT PASS
                    if self.game_state != GameState::Loading {
                    if self.cached_transparent_index_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.transparent_pipeline.unwrap(),
                        );
                        device.cmd_draw_indexed_indirect(
                            command_buffer,
                            self.indirect_buffer_transparent.unwrap(),
                            0,
                            self.cached_transparent_index_count, // Here cached_count is actually draw_count
                            std::mem::size_of::<vk::DrawIndexedIndirectCommand>() as u32,
                        );
                    }
                    }

                    // 3. SUN PASS
                    if self.game_state != GameState::Loading {
                    device.cmd_bind_pipeline(
                        command_buffer,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.opaque_pipeline.unwrap(),
                    );
                    device.cmd_bind_vertex_buffers(
                        command_buffer,
                        0,
                        &[self.sun_vertex_buffer.unwrap()],
                        &[0],
                    );
                    device.cmd_draw(command_buffer, 6, 1, 0, 0);
                    }

                    // 4. UI PASS (Envanter ve Crosshair)
                    device.cmd_bind_pipeline(
                        command_buffer,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.ui_pipeline.unwrap(),
                    );
                    device.cmd_draw(command_buffer, 3, 1, 0, 0); // 3 vertex (Tam ekran üçgeni)

                    // 5. TEXT PASS (Yazılar)
                    if text_vertex_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.text_pipeline.unwrap(),
                        );
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.text_vertex_buffers[image_index as usize]],
                            &[0],
                        );
                        device.cmd_draw(command_buffer, text_vertex_count as u32, 1, 0, 0);
                    }

                    // 6. Kaydı Bitir
                    device.cmd_end_render_pass(command_buffer);
                    device.end_command_buffer(command_buffer).unwrap();

                    // 7. GPU'ya Gönder (Submit)
                    let submit_info = vk::SubmitInfo::default()
                        .wait_semaphores(std::slice::from_ref(&image_available_sem))
                        .wait_dst_stage_mask(&[vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT])
                        .command_buffers(std::slice::from_ref(&command_buffer))
                        .signal_semaphores(std::slice::from_ref(&render_finished_sem));

                    // İşlemi Grafik Kuyruğuna (RTX 3060) fırlatıyoruz ve bittiğinde Fence'i yeşil yakmasını söylüyoruz
                    let graphics_queue =
                        device.get_device_queue(self.graphics_queue_index.unwrap(), 0);
                    device
                        .queue_submit(graphics_queue, &[submit_info], in_flight_fence)
                        .unwrap();

                    // 8. Ekrana Sun (Present)
                    let present_info = vk::PresentInfoKHR::default()
                        .wait_semaphores(std::slice::from_ref(&render_finished_sem))
                        .swapchains(std::slice::from_ref(&swapchain))
                        .image_indices(std::slice::from_ref(&image_index));

                    let present_result =
                        swapchain_loader.queue_present(graphics_queue, &present_info);

                    match present_result {
                        Ok(_is_suboptimal) => {
                            if self.window_resized {
                                self.window_resized = false;
                                self.recreate_swapchain();
                            }
                        }
                        Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                            self.window_resized = false;
                            self.recreate_swapchain();
                        }
                        Err(e) => panic!("Queue present failed: {:?}", e),
                    }
                }

                // === CANLI DASHBOARD (F3 EKRANI) ===
                let now = Instant::now();
                if self.show_debug_menu {
                    let should_update = match self.last_debug_update {
                        Some(t) => now.duration_since(t).as_millis() >= 500, // Yarım saniyede bir
                        None => true,
                    };
                    if should_update {
                        self.last_debug_update = Some(now);
                        self.sys.refresh_memory();
                        self.sys.refresh_cpu_usage();
                        let total_ram = self.sys.total_memory() / 1048576; // MB
                        let used_ram = self.sys.used_memory() / 1048576; // MB
                        let cpu_usage = self.sys.global_cpu_usage();

                        println!("\x1B[2J\x1B[1;1H"); // Terminali Temizle
                        println!("========================================");
                        println!("        CEKY ENGINE - F3 METRİKLERİ     ");
                        println!("========================================");
                        println!(
                            "Kamera       : X:{:.1} Y:{:.1} Z:{:.1}",
                            self.camera_pos.unwrap().x,
                            self.camera_pos.unwrap().y,
                            self.camera_pos.unwrap().z
                        );
                        println!("Yön (Yaw/Pt) : {:.1} / {:.1}", self.yaw, self.pitch);
                        println!("Seçili Slot  : {} (Blok ID: {})", self.inventory.selected_slot, self.inventory.get_selected_block_id());
                        println!(
                            "Noclip Modu  : {}",
                            if self.is_noclip { "AÇIK" } else { "KAPALI" }
                        );
                        println!("----------------------------------------");
                        println!("Aktif Chunk  : {}", self.chunk_cache.len());
                        println!("Sıradaki Ağ  : {}", self.dirty_meshes.len());
                        println!(
                            "Mekanik Ağ   : {} düğüm / {} ağ{}",
                            self.mechanical_graph.node_count(),
                            self.mechanical_graph.network_count(),
                            if self.mechanical_graph.has_pending_rebuild() {
                                " (hesaplanıyor)"
                            } else {
                                ""
                            }
                        );
                        println!(
                            "Boru Ağı     : {} düğüm / {} ağ{}",
                            self.pipe_graph.node_count(),
                            self.pipe_graph.network_count(),
                            if self.pipe_graph.has_pending_work() {
                                " (hesaplanıyor)"
                            } else {
                                ""
                            }
                        );
                        println!(
                            "Elektrik Ağı : {} düğüm / {} ağ",
                            self.electrical_graph.node_count(),
                            self.electrical_graph.network_count()
                        );
                        println!("----------------------------------------");
                        println!("CPU Kullanımı: %{:.1}", cpu_usage);
                        println!("Sistem RAM   : {} MB / {} MB", used_ram, total_ram);
                        println!("Motor VRAM   : ~600 MB (Statik Ayırılmış)"); // Sabit Vertex+Index+UBO ayırımı
                        println!("========================================");
                    }
                }

                // Döngünün hiç durmadan, sürekli bir sonraki kareyi çizmesini talep et
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            _ => (),
        }
    }

    pub(crate) fn run_device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if self.game_state != GameState::Playing || self.inventory.is_open { return; }

        if let DeviceEvent::MouseMotion { delta } = event {
            let x_offset = delta.0 as f32 * self.mouse_sensitivity;
            let y_offset = delta.1 as f32 * self.mouse_sensitivity;

            self.yaw -= x_offset;
            // Fareyi yukarı kaydırınca ekranın da yukarı gitmesi için eksi(-) kullanıyoruz
            self.pitch -= y_offset;

            // Boynumuz kırılmasın diye yukarı/aşağı bakış açısını sınırla
            if self.pitch > 89.0 {
                self.pitch = 89.0;
            }
            if self.pitch < -89.0 {
                self.pitch = -89.0;
            }

            // Trigonometri büyüsü: Euler açılarını 3D yön vektörüne çeviriyoruz
            let front = Vector3::new(
                self.pitch.to_radians().cos() * self.yaw.to_radians().cos(),
                self.pitch.to_radians().cos() * self.yaw.to_radians().sin(),
                self.pitch.to_radians().sin(),
            );
            self.camera_front = Some(front.normalize());
        }
    }
}
