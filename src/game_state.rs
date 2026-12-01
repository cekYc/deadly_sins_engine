#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GameState {
    MainMenu,
    WorldSelect,
    WorldCreate,
    JoinInput,      // Co-op: katılma adresi/kodu girişi
    NicknameInput,  // Co-op: oyuncu adı (nickname) girişi
    Playing,
    PauseMenu,
    Loading,
    /// Grafik/oyun ayarları (ana menüden veya duraklatma menüsünden açılır)
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GameMode {
    Survival,
    Creative,
}

#[derive(Clone, Debug)]
pub struct WorldMetadata {
    pub name: String,
    pub mode: GameMode,
    pub created_at: u64,
    pub seed: u32,
}

// ============================================================================
//  MEVSİM DÖNGÜSÜ (v0.2.3) — her mevsim SEASON_DAYS gün sürer, 4 mevsim döner.
//  Mevsim, ekin/meyve büyüme hızını doğrudan etkiler (kışın büyüme durur).
// ============================================================================

pub const SEASON_DAYS: u32 = 7;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    /// Dünya gününden mevsimi hesapla (gün 0 = ilkbaharın ilk günü).
    pub fn from_day(day: u32) -> Season {
        match (day / SEASON_DAYS) % 4 {
            0 => Season::Spring,
            1 => Season::Summer,
            2 => Season::Autumn,
            _ => Season::Winter,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Season::Spring => "İlkbahar",
            Season::Summer => "Yaz",
            Season::Autumn => "Sonbahar",
            Season::Winter => "Kış",
        }
    }

    /// Bitki büyüme hızı çarpanı: ilkbahar bereketli, kışın büyüme DURUR.
    pub fn growth_multiplier(self) -> f32 {
        match self {
            Season::Spring => 1.3,
            Season::Summer => 1.0,
            Season::Autumn => 0.6,
            Season::Winter => 0.0,
        }
    }

    /// Mevsimin kaçıncı günü (1'den başlar, gösterim için).
    pub fn day_in_season(day: u32) -> u32 {
        (day % SEASON_DAYS) + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mevsimler 7'şer gün döner; kışın büyüme tamamen durur.
    #[test]
    fn seasons_cycle_and_winter_halts_growth() {
        assert_eq!(Season::from_day(0), Season::Spring);
        assert_eq!(Season::from_day(SEASON_DAYS - 1), Season::Spring);
        assert_eq!(Season::from_day(SEASON_DAYS), Season::Summer);
        assert_eq!(Season::from_day(2 * SEASON_DAYS), Season::Autumn);
        assert_eq!(Season::from_day(3 * SEASON_DAYS), Season::Winter);
        assert_eq!(Season::from_day(4 * SEASON_DAYS), Season::Spring); // döngü
        assert_eq!(Season::Winter.growth_multiplier(), 0.0);
        assert!(Season::Spring.growth_multiplier() > Season::Autumn.growth_multiplier());
        assert_eq!(Season::day_in_season(0), 1);
        assert_eq!(Season::day_in_season(SEASON_DAYS), 1);
    }
}
