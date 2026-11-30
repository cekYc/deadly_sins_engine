// Render/oyun dongusu: window_event + device_event — app/mod.rs'ten ayrildi.
use cgmath::InnerSpace; // Vektörleri normalize etmek için gerekli
use cgmath::Vector3;
use winit::event::DeviceEvent; // Saf fare girdisi için!
use winit::keyboard::{KeyCode, PhysicalKey, Key, NamedKey};
use winit::{
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    window::{WindowId, CursorGrabMode},
};

use crate::game_state::{GameState, GameMode};

use crate::inventory::ItemStack;

use crate::physics::DroppedItem;

use super::hud::menu_button_at;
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

                // Ayarlar menüsü: ok tuşları / Enter / Esc
                if self.game_state == GameState::Settings {
                    if kb_event.state.is_pressed() {
                        if let PhysicalKey::Code(keycode) = kb_event.physical_key {
                            self.handle_settings_key(keycode);
                        }
                    }
                    return;
                }

                // Duraklatma menüsünde ESC oyuna döndürür
                if self.game_state == GameState::PauseMenu {
                    if kb_event.state.is_pressed() && !kb_event.repeat {
                        if let PhysicalKey::Code(KeyCode::Escape) = kb_event.physical_key {
                            self.game_state = GameState::Playing;
                            self.keys_down.clear();
                            if let Some(window) = &self.window {
                                let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                window.set_cursor_visible(false);
                            }
                        }
                    }
                    return;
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
                            self.settings.music = !self.settings.music;
                            self.apply_audio_settings();
                            self.settings.save();
                            println!("Müzik: {}", if self.settings.music { "AÇIK" } else { "KAPALI" });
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
                            // Ekranda ayrıntılı performans paneli (hud.rs)
                            self.show_debug_menu = !self.show_debug_menu;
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
                // Ayarlar menüsünde fare hangi satırın üstündeyse o seçilir
                // (yalnızca fare hareket edince — klavye seçimini ezmesin)
                if self.game_state == GameState::Settings {
                    if let Some(extent) = self.swapchain_extent {
                        if let Some(row) = super::hud::settings_row_at(extent, position.y as f32) {
                            self.settings_selection = row;
                        }
                    }
                }
            }
            
            WindowEvent::MouseInput { state, button, .. } => {
                if self.game_state == GameState::Settings {
                    if state.is_pressed()
                        && (button == winit::event::MouseButton::Left || button == winit::event::MouseButton::Right)
                    {
                        let right = button == winit::event::MouseButton::Right;
                        self.handle_settings_click(self.mouse_pos.0 as f32, self.mouse_pos.1 as f32, right);
                    }
                    return;
                }
                if self.game_state != GameState::Playing && state.is_pressed() && button == winit::event::MouseButton::Left {
                    let extent = self.swapchain_extent.unwrap();
                    let ui_scale = ((extent.width as f32) / 600.0).floor().max(2.0);
                    let _mx = self.mouse_pos.0 as f32;
                    let my = self.mouse_pos.1 as f32;
                    
                    if self.game_state == GameState::MainMenu {
                        match menu_button_at(extent, my, 5) {
                            // TEK OYUNCULU
                            Some(0) => {
                                self.load_worlds_list();
                                if self.worlds_list.is_empty() {
                                    self.game_state = GameState::WorldCreate;
                                } else {
                                    self.game_state = GameState::WorldSelect;
                                }
                            }
                            // ÇOK OYUNCU (KATIL)
                            Some(1) => {
                                self.game_state = GameState::JoinInput;
                                self.input_buffer.clear(); // kod ya da IP yazılacak
                            }
                            // İSİM (nickname belirle)
                            Some(2) => {
                                self.game_state = GameState::NicknameInput;
                                self.input_buffer = self.nickname.clone();
                            }
                            // AYARLAR
                            Some(3) => self.open_settings(GameState::MainMenu),
                            // ÇIKIŞ
                            Some(4) => event_loop.exit(),
                            _ => {}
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
                        let resume = |app: &mut Self| {
                            app.game_state = GameState::Playing;
                            if let Some(window) = &app.window {
                                let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                window.set_cursor_visible(false);
                            }
                        };
                        match menu_button_at(extent, my, 4) {
                            // OYUNA DÖN
                            Some(0) => resume(self),
                            // DÜNYAYI PAYLAŞ (LAN host)
                            Some(1) => {
                                if self.net.is_none() {
                                    self.coop_host();
                                }
                                resume(self);
                            }
                            // AYARLAR
                            Some(2) => self.open_settings(GameState::PauseMenu),
                            // KAYDET VE ÇIK
                            Some(3) => {
                                self.coop_disconnect(); // bağlantıyı kapat (port serbest kalsın)
                                self.save_world();
                                self.save_player_data();
                                self.game_state = GameState::MainMenu;
                            }
                            _ => {}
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
            // Kare çizimi (oyun mantığı + render): app/frame_loop.rs
            WindowEvent::RedrawRequested => {
                self.render_frame();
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
