pub mod app;
pub mod vulkan;
pub mod world;
pub mod audio;
pub mod game_state;
pub mod inventory;
pub mod player;
pub mod physics;
pub mod blocks;
pub mod entities;
pub mod models;
pub mod net;
pub mod automation;
pub mod settings;

use winit::event_loop::{ControlFlow, EventLoop};


fn main() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    
    let mut app = app::VoxelEngineApp::default();
    event_loop.run_app(&mut app)?;

    Ok(())
}
