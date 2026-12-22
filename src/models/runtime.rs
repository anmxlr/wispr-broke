use super::*;
const BUILD: &str = "b13599";
const SERVER: &str = "llama-server.exe";

fn package(backend: &str) -> Result<(&'static str, u64, &'static str)> {
    Ok(match backend {
        "cpu" => (
            "cpu",
            27749560,
            "c896b0746d087fa1ba0f69546e205f07a852f8fc547cfb453a6ddb941fc928fb",
        ),
        "gpu" => (
            "vulkan",
            31132018,
            "bd631a954325dc606e0ef02b56497c867284f08fd46d03393036392dd19cb822",
        ),
        _ => bail!("Choose CPU or GPU."),
    })
}

fn directory(root: &Path, backend: &str) -> PathBuf {
    root.join("runtimes")
        .join(format!("llama-{BUILD}-{backend}"))
}

pub fn installed(root: &Path, backend: &str) -> Option<PathBuf> {
    let path = directory(root, backend).join(SERVER);
    path.is_file().then_some(path)
}

pub fn gpu_available(server: &Path) -> Result<bool> {
    let result = Command::new(server)
        .current_dir(server.parent().context("Invalid engine path.")?)
        .arg("--list-devices")
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .context("Could not start llama.cpp.")?;
    ensure!(
        result.status.success(),
        "Could not start llama.cpp. Try the CPU engine."
    );
    Ok([result.stdout, result.stderr].iter().any(|bytes| {
        String::from_utf8_lossy(bytes).lines().any(|line| {
            line.trim_start().split_once(':').is_some_and(|(id, _)| {
                ["Vulkan", "CUDA", "HIP", "ROCm", "SYCL"]
                    .iter()
                    .any(|prefix| {
                        id.strip_prefix(prefix)
                            .is_some_and(|n| n.parse::<u32>().is_ok())
                    })
            })
        })
    }))
}

fn probe(dir: &Path, gpu: bool) -> Result<()> {
    let detected = gpu_available(&dir.join(SERVER))?;
    ensure!(
        !gpu || detected,
        "No Vulkan GPU detected. Update your graphics driver or choose CPU."
    );
    Ok(())
}

pub fn install(root: &Path, backend: &str) -> Result<PathBuf> {
    let (flavor, size, hash) = package(backend)?;
    let target = directory(root, backend);
    if let Some(exe) = installed(root, backend) {
        probe(&target, backend == "gpu")?;
        return Ok(exe);
    }
    let url = format!(
        "https://github.com/ggml-org/llama.cpp/releases/download/{BUILD}/llama-{BUILD}-bin-win-{flavor}-x64.zip"
    );
    let parent = root.join("runtimes");
    fs::create_dir_all(&parent)?;
    let staging = parent.join(format!(
        ".llama-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&staging)?;
    let result = (|| {
        let archive = staging.join("runtime.zip");
        fetch(
            &url,
            &staging.join("download.part"),
            &archive,
            size,
            hash,
            &AtomicBool::new(false),
        )?;
        let dir = staging.join("engine");
        fs::create_dir(&dir)?;
        // Only extract the pinned upstream archive after checking its digest.
        let tar = PathBuf::from(env::var_os("SystemRoot").context("Windows folder unavailable.")?)
            .join("System32/tar.exe");
        ensure!(
            Command::new(tar)
                .arg("-xf")
                .arg(&archive)
                .arg("-C")
                .arg(&dir)
                .creation_flags(CREATE_NO_WINDOW.0)
                .status()?
                .success(),
            "Could not unpack llama.cpp."
        );
        probe(&dir, backend == "gpu")?;
        if target.exists() && !target.join(SERVER).is_file() {
            fs::rename(&target, staging.join("incomplete"))?;
        }
        fs::rename(dir, &target).context("Could not install llama.cpp.")?;
        Ok(target.join(SERVER))
    })();
    let _ = fs::remove_dir_all(staging);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_pinned_engines_are_allowed() {
        assert!(package("../cpu").is_err());
        assert!(package("https://example.com").is_err());
        for name in ["cpu", "gpu"] {
            let (_, size, digest) = package(name).unwrap();
            assert!(size > 0);
            assert_eq!(digest.len(), 64);
        }
    }

    #[test]
    #[ignore = "Downloads official llama.cpp builds and needs a Vulkan GPU"]
    fn install_and_clean_with_both_engines() {
        let root = std::env::temp_dir().join(format!("wispr-engine-test-{}", std::process::id()));
        for backend in ["cpu", "gpu"] {
            let server = install(&root, backend).unwrap();
            assert_eq!(installed(&root, backend), Some(server.clone()));
            let model = std::env::current_dir()
                .unwrap()
                .join(".artifacts/bundle")
                .join(crate::settings::DEFAULT_CLEANUP);
            let text = crate::enhancer::Enhancer {
                model,
                server,
                ..Default::default()
            }
            .run("um please move the meeting to friday", |_| {})
            .unwrap();
            assert!(text.to_lowercase().contains("friday"));
        }
        fs::remove_dir_all(root).unwrap();
    }
}
