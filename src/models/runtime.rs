use std::path::Path;
use std::sync::LazyLock;

use ort::ep::ExecutionProviderDispatch;
use ort::session::{builder::GraphOptimizationLevel, Session};

use super::Model;
use crate::{Algorithm, Cancellation, Device, Error, Result};

// ONNX Runtime allows a single environment for the entire process, across sessions.
static ENVIRONMENT: LazyLock<ort::Result<ort::environment::Environment>> = LazyLock::new(|| {
    ort::init()
        .with_name("hope-re")
        .with_telemetry(false)
        .build()
});

pub struct LoadedModel {
    pub session: Session,
    pub algorithm: Algorithm,
    pub device: Device,
}

fn accelerator(request: Device) -> Option<(Device, ExecutionProviderDispatch)> {
    #[cfg(target_os = "macos")]
    if matches!(request, Device::Auto | Device::Coreml) {
        use ort::ep::coreml::{ComputeUnits, CoreML};
        let provider = CoreML::default()
            .with_subgraphs(true)
            .with_compute_units(ComputeUnits::CPUAndNeuralEngine);
        return Some((Device::Coreml, provider.build()));
    }
    #[cfg(all(feature = "cuda", any(target_os = "windows", target_os = "linux")))]
    if matches!(request, Device::Auto | Device::Cuda) {
        return Some((Device::Cuda, ort::ep::CUDA::default().build()));
    }
    let _ = request;
    None
}

impl LoadedModel {
    pub fn load(
        dir: &Path,
        algorithm: Algorithm,
        requested: Device,
        cancel: &Cancellation,
    ) -> Result<Self> {
        let provider = accelerator(requested);
        if provider.is_none() && !matches!(requested, Device::Auto | Device::Cpu) {
            return Err(anyhow::anyhow!(
                "requested provider {requested:?} is unavailable in this build, use --device cpu"
            )
            .into());
        }
        let model = Model::for_algorithm(algorithm);
        let bytes = model.verified_bytes(dir, cancel)?;
        let env = ENVIRONMENT
            .as_ref()
            .map_err(|e| Error::Model(format!("cannot initialize ONNX Runtime: {e}")))?;
        let build =
            |ep: Option<ExecutionProviderDispatch>| -> std::result::Result<Session, String> {
                let mut builder = Session::builder(env)
                    .map_err(|e| e.to_string())?
                    .with_optimization_level(GraphOptimizationLevel::Level3)
                    .map_err(|e| e.to_string())?;
                if let Some(ep) = ep {
                    builder = builder
                        .with_execution_providers([ep.error_on_failure()])
                        .map_err(|e| e.to_string())?;
                }
                builder
                    .commit_from_memory(&bytes)
                    .map_err(|e| e.to_string())
            };
        if let Some((device, ep)) = provider {
            match build(Some(ep)) {
                Ok(session) => {
                    return Ok(Self {
                        session,
                        algorithm,
                        device,
                    })
                }
                Err(e) if requested != Device::Auto => {
                    let detail = e
                        .split_once("[ONNXRuntimeError]")
                        .map_or(&*e, |(_, msg)| msg);
                    return Err(anyhow::anyhow!(
                        "cannot initialize {device:?}, check the provider libraries or use --device cpu. {}",
                        detail.trim()
                    ).into());
                }
                Err(_) => cancel.check()?,
            }
        }
        let session = build(None)
            .map_err(|e| Error::Model(format!("cannot load {}: {e}", model.path(dir).display())))?;
        Ok(Self {
            session,
            algorithm,
            device: Device::Cpu,
        })
    }
}
