#[derive(Clone, Copy, PartialEq, Debug)]
pub enum GameState {
    MainMenu,
    WorldSelect,
    WorldCreate,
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
