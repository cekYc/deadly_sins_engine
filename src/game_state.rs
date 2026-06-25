#[derive(Clone, Copy, PartialEq, Debug)]
pub enum GameState {
    MainMenu,
    WorldSelect,
    WorldCreate,
    JoinInput,      // Co-op: katılma adresi/kodu girişi
    NicknameInput,  // Co-op: oyuncu adı (nickname) girişi
    Playing,
    PauseMenu,
    Loading,
}

#[derive(Clone, Copy, PartialEq, Debug)]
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
