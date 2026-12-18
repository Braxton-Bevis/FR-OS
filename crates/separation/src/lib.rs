//! Stem separation inside openDJ, without Python: Spleeter for stems within a
//! second or two of loading a track, HTDemucs for high-quality stems in the
//! background. Both run on burn, on the GPU (Metal on macOS, Vulkan on Linux)
//! or on the CPU. See openspec/changes/improve-stem-separation.

#[cfg(target_vendor = "apple")]
pub mod coreml;
pub mod htdemucs;
#[cfg(any(target_os = "ios", all(test, target_os = "macos")))]
pub mod isolation;
pub mod rates;
pub mod spleeter;
pub mod stft;

/// Burn uses Metal on Apple devices and Vulkan on Linux and Windows.
pub type Gpu = burn::backend::Wgpu;
/// burn's CPU backend, multi-threaded.
pub type Cpu = burn::backend::NdArray<f32>;

/// CubeCL 0.9 selects Vulkan by default on iOS. Use Metal and the WGSL
/// compiler. Its memory manager marks buffers for indirect execution,
/// a feature missing on some adapters including the iOS simulator.
/// Signal CPU retry before WGPU would raise a validation error.
#[cfg(target_os = "ios")]
pub fn init_ios_metal() -> Result<(), String> {
    use burn::backend::wgpu::{
        graphics::Metal, init_setup, MemoryConfiguration, RuntimeOptions, WgpuDevice,
    };
    static METAL: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    METAL
        .get_or_init(|| {
            // The default sliced pools size their pages from Metal's maximum
            // buffer length, which can consume most of the app's memory budget.
            // Allocate by tensor size and submit smaller batches on mobile.
            let options = RuntimeOptions {
                memory_config: MemoryConfiguration::ExclusivePages,
                tasks_max: 8,
            };
            let setup = init_setup::<Metal>(&WgpuDevice::default(), options);
            let adapter = &setup.adapter;
            let caps = adapter.get_downlevel_capabilities();
            if !caps
                .flags
                .contains(wgpu::DownlevelFlags::INDIRECT_EXECUTION)
            {
                return Err("Metal adapter lacks indirect execution".into());
            }
            eprintln!("HTDemucs using Metal on {}", adapter.get_info().name);
            Ok(())
        })
        .clone()
}

/// The sample rate both models were trained at.
pub const SAMPLE_RATE: u32 = 44_100;

pub use burn;

/// Keeps the GPU's kernel tuning cache in `dir`. Left alone, burn writes it
/// to `target/` under the working directory, which is `/` for an app opened
/// from the Finder: creating the file there panics while burn holds its
/// tuner lock, and every GPU separation after that fails on the poisoned
/// lock. Call before the first GPU separation; later calls do nothing.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
pub fn set_gpu_cache_dir(dir: std::path::PathBuf) {
    static SET: std::sync::Once = std::sync::Once::new();
    SET.call_once(|| {
        use burn::cubecl::config::{cache::CacheConfig, GlobalConfig};
        let _ = std::fs::create_dir_all(&dir);
        let mut config = GlobalConfig::default().override_from_env();
        config.autotune.cache = CacheConfig::File(dir);
        // Panics only if the GPU was used already; it keeps its own then.
        let _ = std::panic::catch_unwind(|| GlobalConfig::set(config));
    });
}

/// Does nothing: iPadOS keeps no file cache.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub fn set_gpu_cache_dir(_dir: std::path::PathBuf) {}

pub use demucs_core::dsp::resample::resample_channel as resample;

/// Whether the GPUs burn can separate on (through Vulkan, as on Windows)
/// are all built into the processor: no graphics card of its own among
/// them, or no GPU at all.
#[cfg(windows)]
pub fn gpu_is_integrated_only() -> bool {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..Default::default()
    });
    let types: Vec<wgpu::DeviceType> = instance
        .enumerate_adapters(wgpu::Backends::VULKAN)
        .iter()
        .map(|a| a.get_info().device_type)
        .collect();
    integrated_only(&types)
}

#[cfg(any(windows, test))]
fn integrated_only(types: &[wgpu::DeviceType]) -> bool {
    !types.contains(&wgpu::DeviceType::DiscreteGpu)
}

#[cfg(test)]
mod gpu_tests {
    use wgpu::DeviceType::*;

    #[test]
    fn a_graphics_card_beside_the_built_in_gpu_counts() {
        assert!(super::integrated_only(&[IntegratedGpu]));
        assert!(super::integrated_only(&[]));
        assert!(super::integrated_only(&[IntegratedGpu, Cpu]));
        assert!(!super::integrated_only(&[IntegratedGpu, DiscreteGpu]));
    }
}

#[cfg(all(
    test,
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
mod tests {
    use burn::cubecl::config::{cache::CacheConfig, GlobalConfig};

    #[test]
    fn the_gpu_tuning_cache_goes_where_we_say_not_under_the_working_directory() {
        let dir = std::env::temp_dir().join(format!("opendj-gpu-cache-{}", std::process::id()));
        super::set_gpu_cache_dir(dir.clone());
        match &GlobalConfig::get().autotune.cache {
            CacheConfig::File(p) => assert_eq!(p, &dir),
            other => panic!("{other:?}"),
        }
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(dir);
    }
}
