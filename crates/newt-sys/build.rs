fn main() {
    println!("cargo:rerun-if-env-changed=NEWT_SRC_DIR");
    println!("cargo:rerun-if-env-changed=NEWT_BUILD_DIR");
    println!("cargo:rerun-if-changed=csrc/CMakeLists.txt");
    println!("cargo:rerun-if-changed=csrc/newt_ffi.h");
    println!("cargo:rerun-if-changed=csrc/newt_ffi.cpp");

    #[cfg(feature = "native")]
    native_build::run();
}

#[cfg(feature = "native")]
mod native_build {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    pub fn run() {
        let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
        let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
        let header_path = manifest_dir.join("csrc/newt_ffi.h");

        let bindings = bindgen::Builder::default()
            .header(header_path.to_str().unwrap())
            .parse_callbacks(Box::new(bindgen::CargoCallbacks::new()))
            .allowlist_function("newt_ffi_.*")
            .allowlist_type("newt_.*")
            .generate()
            .expect("bindgen failed on csrc/newt_ffi.h");
        bindings
            .write_to_file(out_dir.join("bindings.rs"))
            .expect("failed to write bindings.rs");

        let lib_dir = if let Ok(prebuilt) = env::var("NEWT_BUILD_DIR") {
            let p = PathBuf::from(prebuilt);
            if p.join("lib").is_dir() {
                p.join("lib")
            } else {
                p
            }
        } else {
            build_via_cmake(&manifest_dir)
        };

        println!("cargo:rustc-link-search=native={}", lib_dir.display());
        println!("cargo:rustc-link-lib=dylib=newt_ffi");
        println!("cargo:rustc-env=NEWT_FFI_LIB_DIR={}", lib_dir.display());

        let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
        if target_os == "macos" {
            println!("cargo:rustc-link-arg=-Wl,-rpath,@loader_path");
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());
        } else if target_os == "linux" {
            println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
            println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../lib");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());
        }

        copy_runtime_libs(&lib_dir, &out_dir);
    }

    fn build_via_cmake(manifest_dir: &Path) -> PathBuf {
        let newt_src = env::var("NEWT_SRC_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| manifest_dir.join("../../../newt"));
        let newt_src = fs::canonicalize(&newt_src).unwrap_or_else(|e| {
            panic!(
                "Could not locate ../newt at {} (set NEWT_SRC_DIR to override): {e}",
                newt_src.display()
            )
        });
        // Strip Windows `\\?\` verbatim prefix from `fs::canonicalize`, which breaks CMake/Ninja paths.
        let newt_src_raw = newt_src.to_string_lossy();
        let newt_src_clean = newt_src_raw
            .strip_prefix(r"\\?\")
            .unwrap_or(&newt_src_raw)
            .replace('\\', "/");

        let mut cfg = cmake::Config::new(manifest_dir.join("csrc"));
        cfg.profile("Release");
        cfg.define("NEWT_SRC_DIR", &newt_src_clean);
        if env::var("NEWT_PORTABLE").is_ok_and(|v| v == "1") {
            cfg.define("GGML_NATIVE", "OFF");
        }

        if Command::new("ninja").arg("--version").output().is_ok() {
            cfg.generator("Ninja");
        }

        if env::var_os("CARGO_FEATURE_METAL").is_some() {
            cfg.define("GGML_METAL", "ON");
            cfg.define("GGML_METAL_EMBED_LIBRARY", "ON");
        } else if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
            cfg.define("GGML_METAL", "OFF");
        }

        if env::var_os("CARGO_FEATURE_VULKAN").is_some() {
            cfg.define("GGML_VULKAN", "ON");
        }
        if env::var_os("CARGO_FEATURE_CUDA").is_some() {
            cfg.define("GGML_CUDA", "ON");
            if let Ok(archs) = env::var("NEWT_CUDA_ARCHS") {
                cfg.define("CMAKE_CUDA_ARCHITECTURES", archs);
            } else if env::var("NEWT_PORTABLE").is_ok_and(|v| v == "1") {
                cfg.define(
                    "CMAKE_CUDA_ARCHITECTURES",
                    "75-virtual;80-virtual;86-real;89-real;120a-real",
                );
            } else {
                cfg.define("CMAKE_CUDA_ARCHITECTURES", "native");
            }
        }
        if env::var_os("CARGO_FEATURE_ROCM").is_some() {
            cfg.define("GGML_HIP", "ON");
            if let Ok(targets) = env::var("NEWT_ROCM_TARGETS") {
                cfg.define("AMDGPU_TARGETS", targets);
            } else if env::var("NEWT_PORTABLE").is_err() {
                if let Ok(out) = Command::new("rocminfo").output() {
                    if out.status.success() {
                        let text = String::from_utf8_lossy(&out.stdout);
                        if let Some(gfx) = text
                            .lines()
                            .filter_map(|l| l.trim().strip_prefix("Name:"))
                            .map(str::trim)
                            .find(|v| v.starts_with("gfx"))
                        {
                            cfg.define("AMDGPU_TARGETS", gfx);
                        }
                    }
                }
            }
            if env::var_os("HIP_PATH").is_none() {
                if let Ok(out) = Command::new("hipconfig").arg("-R").output() {
                    if out.status.success() {
                        let hip_path = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        if !hip_path.is_empty() {
                            cfg.env("HIP_PATH", &hip_path);
                        }
                    }
                }
            }
            if env::var_os("HIPCXX").is_none() {
                if let Ok(out) = Command::new("hipconfig").arg("-l").output() {
                    if out.status.success() {
                        let llvm_bin = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        if !llvm_bin.is_empty() {
                            cfg.env("HIPCXX", format!("{llvm_bin}/clang"));
                        }
                    }
                }
            }
        }
        if env::var_os("CARGO_FEATURE_DYNAMIC_BACKENDS").is_some() {
            cfg.define("GGML_BACKEND_DL", "ON");
            cfg.define("GGML_NATIVE", "OFF");
            if env::var("NEWT_PORTABLE").is_ok_and(|v| v == "1") {
                cfg.define("GGML_CPU_ALL_VARIANTS", "ON");
            }
        }

        let dst = cfg.build();
        dst.join("lib")
    }

    fn copy_runtime_libs(lib_dir: &Path, out_dir: &Path) {
        let Some(profile_dir) = out_dir
            .ancestors()
            .find(|p| p.file_name().and_then(|n| n.to_str()) == Some("build"))
            .and_then(|p| p.parent())
        else {
            return;
        };
        let deps_dir = profile_dir.join("deps");
        let Ok(entries) = fs::read_dir(lib_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let is_runtime = name.ends_with(".so")
                || name.contains(".so.")
                || name.ends_with(".dylib")
                || name.ends_with(".dll");
            if !is_runtime {
                continue;
            }
            let _ = fs::copy(&path, profile_dir.join(name));
            if deps_dir.is_dir() {
                let _ = fs::copy(&path, deps_dir.join(name));
            }
        }
    }
}
