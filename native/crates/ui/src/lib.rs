//! Isorun's UI toolkit on egui: what every screen of the native app shares.

pub mod crypt;
pub mod fonts;
pub mod fullscreen;
pub mod harness;
pub mod keys;
pub mod pointer;
pub mod safe;
pub mod scroll;
pub mod text;
pub mod theme;
pub mod tiles;
pub mod view3d;
pub mod widgets;

use std::sync::Arc;

/// The fonts and the web build's look on an egui context.
pub fn install(ctx: &egui::Context) {
    fonts::install(ctx);
    theme::install(ctx);
}

/// The wgpu device Isorun asks for: the adapter's own limits, as the renderer's atlas pages want
/// more than the defaults.
pub fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    configuration(wgpu_setup())
}

/// The same device on WebGL2 alone: Chrome on Linux composites a WebGPU canvas with OpenGL unless
/// its Vulkan flag is on, and hands the frame over in the wrong memory layout (the page shows in
/// shuffled blocks).
pub fn webgl_options() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut setup = wgpu_setup();
    setup.instance_descriptor.backends = wgpu::Backends::GL;
    configuration(setup)
}

fn wgpu_setup() -> eframe::egui_wgpu::WgpuSetupCreateNew {
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.device_descriptor = Arc::new(|adapter| wgpu::DeviceDescriptor { label: Some("isorun"), required_limits: adapter.limits(), ..Default::default() });
    setup
}

fn configuration(setup: eframe::egui_wgpu::WgpuSetupCreateNew) -> eframe::egui_wgpu::WgpuConfiguration {
    eframe::egui_wgpu::WgpuConfiguration { wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(setup), ..Default::default() }
}
