use crate::invalid;
use gateway_plugin_sdk::{ErrorCode, PluginFault};
use serde_json::Value;
use std::{ffi::OsString, path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
};

const LIMIT: usize = 2 * 1024 * 1024;
fn fault(message: impl Into<String>) -> PluginFault {
    PluginFault::new(ErrorCode::Fault, message)
}
struct Worker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
pub struct Engine {
    command: Vec<OsString>,
    worker: Mutex<Option<Worker>>,
    directory: Option<PathBuf>,
}

#[cfg(any(feature = "bundled-engine", test))]
pub(crate) fn extract_engine_archive(
    bytes: &[u8],
    directory: &std::path::Path,
) -> std::io::Result<()> {
    let mut archive = tar::Archive::new(lzma_rust2::XzReader::new(
        std::io::Cursor::new(bytes),
        false,
    ));
    archive.set_preserve_permissions(true);
    archive.set_preserve_ownerships(false);
    archive.set_preserve_mtime(false);
    archive.unpack(directory)
}

impl Engine {
    pub fn command(command: Vec<OsString>) -> Self {
        Self {
            command,
            worker: Mutex::new(None),
            directory: None,
        }
    }

    #[cfg(feature = "bundled-engine")]
    pub fn bundled() -> std::io::Result<Self> {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        // 宿主 cwd 是本次插件实例的私有包目录，退出后由宿主回收。
        // /tmp 在正式容器中为 noexec；引擎及其动态库都应位于插件执行目录。
        let directory = std::env::current_dir()?.join(format!(
            ".model-health-{}-{}",
            std::process::id(),
            crate::now_nanos()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&directory)?;
        let path = directory.join("meow-engine");
        let result = (|| {
            extract_engine_archive(include_bytes!(env!("MEOW_ENGINE_BINARY")), &directory)?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
        })();
        if let Err(error) = result {
            let _ = std::fs::remove_dir_all(&directory);
            return Err(error);
        }
        let mut engine = Self::command(vec![path.into_os_string()]);
        engine.directory = Some(directory);
        Ok(engine)
    }

    pub async fn query(&self, request: Value) -> Result<Value, PluginFault> {
        let mut slot = self.worker.lock().await;
        if slot.is_none() {
            let program = self
                .command
                .first()
                .ok_or_else(|| fault("检测引擎命令为空"))?;
            let mut command = Command::new(program);
            command.args(&self.command[1..]);
            if let Some(directory) = &self.directory {
                // PyInstaller onefile 也会解压动态库，不能再使用系统 /tmp。
                command.env("TMPDIR", directory);
            }
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .kill_on_drop(true)
                .spawn()
                .map_err(|e| fault(format!("检测引擎启动失败：{e}")))?;
            let input = child
                .stdin
                .take()
                .ok_or_else(|| fault("检测引擎没有输入管道"))?;
            let output = BufReader::new(
                child
                    .stdout
                    .take()
                    .ok_or_else(|| fault("检测引擎没有输出管道"))?,
            );
            *slot = Some(Worker {
                child,
                input,
                output,
            });
        }
        // A cancelled parent must drop the in-flight worker, not leave its late
        // response queued for the next unrelated query.
        let mut worker = slot.take().unwrap();
        let result = tokio::time::timeout(Duration::from_secs(20), worker.exchange(request)).await;
        match result {
            Ok(Ok(value)) => {
                *slot = Some(worker);
                Ok(value)
            }
            Ok(Err(error)) => {
                *slot = None;
                Err(error)
            }
            Err(_) => {
                *slot = None;
                Err(PluginFault::new(ErrorCode::Timeout, "检测引擎响应超时"))
            }
        }
    }
}

impl Worker {
    async fn exchange(&mut self, request: Value) -> Result<Value, PluginFault> {
        let mut bytes = serde_json::to_vec(&request).map_err(|_| invalid("检测输入编码失败"))?;
        if bytes.len() >= LIMIT {
            return Err(invalid("检测输入超过大小限制"));
        }
        bytes.push(b'\n');
        self.input
            .write_all(&bytes)
            .await
            .map_err(|e| fault(format!("检测引擎写入失败：{e}")))?;
        self.input
            .flush()
            .await
            .map_err(|e| fault(format!("检测引擎写入失败：{e}")))?;
        let mut output = Vec::new();
        (&mut self.output)
            .take((LIMIT + 1) as u64)
            .read_until(b'\n', &mut output)
            .await
            .map_err(|e| fault(format!("检测引擎读取失败：{e}")))?;
        if output.len() > LIMIT || output.last() != Some(&b'\n') {
            return Err(fault("检测引擎返回超限或中断的响应"));
        }
        let reply: Value =
            serde_json::from_slice(&output).map_err(|_| fault("检测引擎返回了无效 JSON"))?;
        if reply["ok"] != true {
            return Err(invalid(format!(
                "检测引擎：{}",
                reply["error"].as_str().unwrap_or("invalid_response")
            )));
        }
        Ok(reply["data"].clone())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(path) = &self.directory {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::extract_engine_archive;

    const FIXTURE_TAR_XZ: &[u8] = &[
        0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00, 0x00, 0x04, 0xe6, 0xd6, 0xb4, 0x46, 0x02, 0x00, 0x21,
        0x01, 0x10, 0x00, 0x00, 0x00, 0xa8, 0x70, 0x8e, 0x86, 0xe0, 0x27, 0xff, 0x00, 0x93, 0x5d,
        0x00, 0x36, 0x99, 0x4a, 0x45, 0x96, 0xd6, 0x91, 0x98, 0xc0, 0x69, 0xe8, 0x52, 0xd7, 0x5f,
        0x5b, 0x49, 0x6a, 0x4f, 0xd9, 0xce, 0xe0, 0xce, 0x54, 0x3b, 0xf7, 0x13, 0x9c, 0x84, 0x1e,
        0xca, 0x24, 0x1d, 0xa6, 0xc6, 0xcb, 0xa3, 0x46, 0xf5, 0xf2, 0xc2, 0xd7, 0xf6, 0x58, 0xe3,
        0xf1, 0x03, 0xbb, 0xf7, 0xfa, 0x12, 0xb9, 0x69, 0x90, 0xe7, 0xc3, 0x24, 0x53, 0x5c, 0x92,
        0x6a, 0xa1, 0x18, 0xf2, 0x45, 0xc1, 0x70, 0xc1, 0x4d, 0x39, 0xac, 0xe7, 0x60, 0x93, 0xca,
        0xbe, 0xcb, 0xf9, 0x2f, 0x69, 0xe6, 0x70, 0x43, 0x0d, 0xf0, 0x6e, 0xa1, 0x36, 0x6e, 0x38,
        0x11, 0x1c, 0x04, 0x5f, 0x60, 0x1e, 0x10, 0xb3, 0x10, 0xa8, 0xf8, 0x09, 0x68, 0xff, 0xfb,
        0x52, 0x6e, 0xcf, 0xda, 0x0e, 0x3f, 0xfd, 0x51, 0x90, 0x26, 0xc9, 0xd3, 0xf3, 0x30, 0xb0,
        0x7c, 0xf9, 0xb6, 0xe5, 0x47, 0xda, 0x6b, 0x99, 0x0d, 0x6e, 0x59, 0x1e, 0xb3, 0xed, 0x3f,
        0xc4, 0xd9, 0x48, 0xc5, 0x48, 0x14, 0x00, 0xb0, 0x0c, 0x01, 0x32, 0x31, 0x00, 0x00, 0x00,
        0x7c, 0xa7, 0x95, 0x87, 0x58, 0x0a, 0x3a, 0x27, 0x00, 0x01, 0xaf, 0x01, 0x80, 0x50, 0x00,
        0x00, 0xdd, 0xc6, 0x9a, 0x97, 0xb1, 0xc4, 0x67, 0xfb, 0x02, 0x00, 0x00, 0x00, 0x00, 0x04,
        0x59, 0x5a,
    ];

    #[test]
    fn extract_engine_archive_unpacks_valid_tar_xz_and_rejects_corrupt() {
        let dir = std::env::temp_dir().join(format!(
            "model-health-extract-test-{}-{}",
            std::process::id(),
            crate::now_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        extract_engine_archive(FIXTURE_TAR_XZ, &dir).unwrap();
        assert_eq!(
            std::fs::read(dir.join("meow-engine")).unwrap(),
            b"hello-engine"
        );
        assert_eq!(
            std::fs::read(dir.join("_internal/test.txt")).unwrap(),
            b"lib-data"
        );
        let corrupt = std::env::temp_dir().join(format!(
            "model-health-extract-bad-{}-{}",
            std::process::id(),
            crate::now_nanos()
        ));
        std::fs::create_dir_all(&corrupt).unwrap();
        assert!(extract_engine_archive(b"not-xz-data", &corrupt).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&corrupt);
    }
}
