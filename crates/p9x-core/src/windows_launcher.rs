/// Generates the Windows `.bat` launcher script that captures Roblox Studio
/// and pushes a low-latency video feed to the HADES RTMP/SRT ingest endpoint.
/// Mirrors `windows_launcher.js::buildWindowsLauncherBat`.
pub fn build_windows_launcher_bat(
    server_host: &str,
    ingest_port: u16,
    stream_key: &str,
    fps: u32,
) -> String {
    let host = if server_host.trim().is_empty() {
        "10.0.0.8"
    } else {
        server_host.trim()
    };
    let port = if ingest_port == 0 { 19355 } else { ingest_port };
    let key = if stream_key.trim().is_empty() {
        "roblox"
    } else {
        stream_key.trim()
    };
    let target_fps = fps.clamp(15, 60);

    format!(
        "@echo off\r\n\
title Projecto 9x - Roblox Live Capture Launcher\r\n\
setlocal enabledelayedexpansion\r\n\
set HOST={host}\r\n\
set PORT={port}\r\n\
set KEY={key}\r\n\
set FPS={target_fps}\r\n\
echo ============================================================\r\n\
echo  Projecto 9x - Roblox Live Capture -> rtmp://%HOST%:%PORT%/live/%KEY%\r\n\
echo ============================================================\r\n\
where ffmpeg >nul 2>&1\r\n\
if errorlevel 1 (\r\n\
  echo [ERROR] FFmpeg no encontrado en PATH. Instala FFmpeg en Windows.\r\n\
  pause\r\n\
  exit /b 1\r\n\
)\r\n\
ffmpeg -y -f gdigrab -framerate %FPS% -i title=\"Roblox\" -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -b:v 4500k -maxrate 4500k -bufsize 9000k -g 60 -f flv \"rtmp://%HOST%:%PORT%/live/%KEY%\"\r\n\
pause\r\n"
    )
}
