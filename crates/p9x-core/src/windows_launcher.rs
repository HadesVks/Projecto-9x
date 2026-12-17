use crate::error::{P9xError, P9xResult};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

pub const DEFAULT_LAUNCHER_HOST: &str = "10.0.0.8";
pub const DEFAULT_LAUNCHER_PORT: u16 = 19550;
pub const DEFAULT_LAUNCHER_PLACE_ID: &str = "109216433193290";

/// Supported capture quality presets for the Windows Roblox Live launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LauncherQuality {
    P480,
    #[default]
    P720,
    P1080,
}

impl LauncherQuality {
    /// Strict parser for HTTP query parameters: rejects unknown or unsafe values.
    pub fn parse_strict(raw: Option<&str>) -> P9xResult<Self> {
        let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::P720);
        };
        match value {
            "480p30" => Ok(Self::P480),
            "720p30" => Ok(Self::P720),
            "1080p30" => Ok(Self::P1080),
            _ => Err(P9xError::BadRequest(format!(
                "Calidad de captura no válida: '{value}'. Usa 480p30, 720p30 o 1080p30."
            ))),
        }
    }

    /// Lenient parser matching `windows_launcher.js` fallback behavior.
    pub fn from_legacy(raw: Option<&str>) -> Self {
        match raw {
            Some("1080p30") => Self::P1080,
            Some("480p30") => Self::P480,
            _ => Self::P720,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::P480 => "480p30",
            Self::P720 => "720p30",
            Self::P1080 => "1080p30",
        }
    }

    pub const fn max_edge(self) -> u32 {
        match self {
            Self::P1080 => 1920,
            Self::P480 => 854,
            Self::P720 => 1280,
        }
    }

    pub const fn bitrate_kbps(self) -> u32 {
        match self {
            Self::P1080 => 6000,
            Self::P480 => 2000,
            Self::P720 => 3500,
        }
    }

    pub const fn recovery_bitrate_kbps(self) -> u32 {
        match self {
            Self::P1080 => 4500,
            Self::P480 => 1500,
            Self::P720 => 2500,
        }
    }
}

/// Validated parameters for rendering the Windows Roblox capture `.bat` launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsLauncherOptions {
    pub host: String,
    pub port: u16,
    pub place_id: String,
    pub quality: LauncherQuality,
}

impl Default for WindowsLauncherOptions {
    fn default() -> Self {
        Self {
            host: DEFAULT_LAUNCHER_HOST.to_string(),
            port: DEFAULT_LAUNCHER_PORT,
            place_id: DEFAULT_LAUNCHER_PLACE_ID.to_string(),
            quality: LauncherQuality::P720,
        }
    }
}

impl WindowsLauncherOptions {
    /// Validates every parameter strictly to prevent `cmd.exe` batch injection
    /// (`%`, `&`, `|`, `>`, `<`, `^`, quotes, whitespace, control characters).
    pub fn validate(&self) -> P9xResult<()> {
        validate_batch_host(&self.host)?;
        if self.port == 0 {
            return Err(P9xError::BadRequest(
                "El puerto de ingesta debe estar entre 1 y 65535.".into(),
            ));
        }
        validate_place_id(&self.place_id)?;
        Ok(())
    }
}

fn is_safe_host_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')
}

/// Validates a host value against batch metacharacters (`%`, `&`, `|`, `>`, `<`, `^`, etc.).
pub fn validate_batch_host(host: &str) -> P9xResult<&str> {
    if host.is_empty() || host.len() > 253 {
        return Err(P9xError::BadRequest(
            "Host de destino vacío o demasiado largo.".into(),
        ));
    }
    if !host.chars().all(is_safe_host_char) {
        return Err(P9xError::BadRequest(
            "Host de destino contiene caracteres no permitidos para batch.".into(),
        ));
    }
    Ok(host)
}

/// Validates a Roblox place ID (ASCII digits only).
pub fn validate_place_id(place_id: &str) -> P9xResult<&str> {
    if place_id.is_empty() || place_id.len() > 32 || !place_id.chars().all(|c| c.is_ascii_digit()) {
        return Err(P9xError::BadRequest(
            "placeId inválido: debe contener únicamente dígitos.".into(),
        ));
    }
    Ok(place_id)
}

fn sanitize_host_legacy(host_ip: &str) -> String {
    let source = if host_ip.is_empty() {
        DEFAULT_LAUNCHER_HOST
    } else {
        host_ip
    };
    let cleaned: String = source.chars().filter(|&c| is_safe_host_char(c)).collect();
    if cleaned.is_empty() {
        DEFAULT_LAUNCHER_HOST.to_string()
    } else {
        cleaned
    }
}

fn sanitize_place_legacy(place_id: &str) -> String {
    let source = if place_id.is_empty() {
        DEFAULT_LAUNCHER_PLACE_ID
    } else {
        place_id
    };
    let cleaned: String = source.chars().filter(|c| c.is_ascii_digit()).collect();
    if cleaned.is_empty() {
        DEFAULT_LAUNCHER_PLACE_ID.to_string()
    } else {
        cleaned
    }
}

/// Embedded C# source for `p9x_grab_v8.exe` (exclusive RobloxPlayerBeta window capture + Anti-AFK).
/// Must stay byte-for-byte identical to `grabCs` in `windows_launcher.js`.
const GRAB_CS_SOURCE: &str = r#"using System;
using System.Diagnostics;
using System.IO;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Threading;

public class P9xGrab {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct PT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct BITMAPINFO {
    public uint biSize; public int biWidth; public int biHeight; public ushort biPlanes;
    public ushort biBitCount; public uint biCompression; public uint biSizeImage;
    public int biXPelsPerMeter; public int biYPelsPerMeter; public uint biClrUsed; public uint biClrImportant;
    public uint bmiColor0;
  }
  [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT {
    public int dx, dy; public uint mouseData, dwFlags, time; public IntPtr dwExtraInfo;
  }
  [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT {
    public ushort wVk, wScan; public uint dwFlags, time; public IntPtr dwExtraInfo;
  }
  [StructLayout(LayoutKind.Sequential)] public struct HARDWAREINPUT {
    public uint uMsg; public ushort wParamL, wParamH;
  }
  [StructLayout(LayoutKind.Explicit)] public struct INPUTUNION {
    [FieldOffset(0)] public MOUSEINPUT mi;
    [FieldOffset(0)] public KEYBDINPUT ki;
    [FieldOffset(0)] public HARDWAREINPUT hi;
  }
  [StructLayout(LayoutKind.Sequential)] public struct INPUT {
    public uint type;
    public INPUTUNION u;
  }
  [StructLayout(LayoutKind.Sequential)] public struct LASTINPUTINFO {
    public uint cbSize;
    public uint dwTime;
  }

  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  delegate bool EnumWindowsProc(IntPtr h, IntPtr param);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumWindowsProc callback, IntPtr param);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h, int command);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] pInputs, int cbSize);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint uCode, uint uMapType);
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LASTINPUTINFO plii);
  [DllImport("kernel32.dll")] static extern uint SetThreadExecutionState(uint esFlags);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref PT p);
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr hdc);

  static uint GetOsIdleMs() {
    LASTINPUTINFO lii = new LASTINPUTINFO();
    lii.cbSize = (uint)Marshal.SizeOf(typeof(LASTINPUTINFO));
    if (!GetLastInputInfo(ref lii)) return 0;
    return unchecked((uint)Environment.TickCount - lii.dwTime);
  }

  static void SendAntiAfkPulse() {
    ushort scan = (ushort)MapVirtualKey(0x7E, 0); // VK_F15 (no activa ShiftLock/menus en Roblox)
    int sz = Marshal.SizeOf(typeof(INPUT));
    INPUT[] inp = new INPUT[4];
    inp[0].type = 0; inp[0].u.mi.dx = 1; inp[0].u.mi.dy = 0; inp[0].u.mi.dwFlags = 0x0001; // MOUSEEVENTF_MOVE
    inp[1].type = 1; inp[1].u.ki.wVk = 0x7E; inp[1].u.ki.wScan = scan; inp[1].u.ki.dwFlags = 0; // KEYDOWN
    inp[2].type = 1; inp[2].u.ki.wVk = 0x7E; inp[2].u.ki.wScan = scan; inp[2].u.ki.dwFlags = 0x0002; // KEYUP
    inp[3].type = 0; inp[3].u.mi.dx = -1; inp[3].u.mi.dy = 0; inp[3].u.mi.dwFlags = 0x0001;
    SendInput(4, inp, sz);
  }

  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr hdc);
  [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr hdc);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleBitmap(IntPtr hdc, int cx, int cy);
  [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr hdc, ref BITMAPINFO pbmi, uint usage, out IntPtr ppvBits, IntPtr hSec, uint off);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr hdc, IntPtr h);
  [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr h);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr dst, int x, int y, int w, int h, IntPtr src, int sx, int sy, int rop);
  [DllImport("gdi32.dll")] static extern bool StretchBlt(IntPtr dst, int xd, int yd, int wd, int hd, IntPtr src, int xs, int ys, int ws, int hs, int rop);
  [DllImport("gdi32.dll")] static extern int SetStretchBltMode(IntPtr hdc, int mode);

  [DllImport("gdi32.dll")] static extern bool SetBrushOrgEx(IntPtr hdc, int x, int y, IntPtr old);
  [DllImport("gdi32.dll")] static extern bool GdiFlush();
  [DllImport("gdi32.dll")] static extern bool PatBlt(IntPtr hdc, int x, int y, int w, int h, int rop);

  static IntPtr FindRoblox(out uint pid) {
    uint bestPid = 0;
    IntPtr best = IntPtr.Zero;
    int largest = 0;
    IntPtr foreground = GetForegroundWindow();
    var players = new System.Collections.Generic.HashSet<uint>();
    foreach (Process process in Process.GetProcessesByName("RobloxPlayerBeta")) {
      using (process) players.Add((uint)process.Id);
    }
    if (players.Count > 0) {
      EnumWindows(delegate(IntPtr window, IntPtr unused) {
        uint owner;
        GetWindowThreadProcessId(window, out owner);
        RECT client;
        if (!players.Contains(owner) || !IsWindowVisible(window)) return true;
        bool minimized = IsIconic(window);
        if (!GetClientRect(window, out client) || (!minimized && (client.R < 200 || client.B < 150))) return true;
        int area = minimized ? 1 : client.R * client.B;
        if (window == foreground || area > largest) {
          best = window;
          bestPid = owner;
          largest = area;
        }
        return window != foreground;
      }, IntPtr.Zero);
    }
    pid = bestPid;
    return best;
  }

  static void CaptureSize(int width, int height, int limit, out int w, out int h) {
    double ratio = Math.Min(1.0, (double)limit / Math.Max(width, height));
    w = Math.Max(2, (int)Math.Round(width * ratio / 2) * 2);
    h = Math.Max(2, (int)Math.Round(height * ratio / 2) * 2);
  }

  static bool CopyImage(IntPtr dst, int w, int h, IntPtr src, int x, int y, int cw, int ch) {
    const int SRCCOPY = 0x00CC0020;
    if (w == cw && h == ch) return BitBlt(dst, 0, 0, w, h, src, x, y, SRCCOPY);
    return StretchBlt(dst, 0, 0, w, h, src, x, y, cw, ch, SRCCOPY);
  }

  static bool HasImage(byte[] pixels) {
    int step = Math.Max(4, pixels.Length / 4 / 97 * 4);
    for (int i = 0; i + 2 < pixels.Length; i += step) {
      if (pixels[i] > 5 || pixels[i + 1] > 5 || pixels[i + 2] > 5) return true;
    }
    return false;
  }

  static bool TryRoute(string host, int port, int waitMs, string route) {
    using (TcpClient socket = new TcpClient()) {
      try {
        IAsyncResult pending = socket.BeginConnect(host, port, null, null);
        using (WaitHandle ready = pending.AsyncWaitHandle) {
          if (!ready.WaitOne(waitMs)) return false;
          socket.EndConnect(pending);
        }
        Console.WriteLine(host + "|" + route);
        return true;
      } catch (SocketException) {
        return false;
      }
    }
  }

  static int Main(string[] args) {
    if (args.Length < 2) return 2;
    if (args[0] == "--route" && args.Length >= 5) {
      int port = int.Parse(args[1]);
      string lan = args[2], tailscale = args[3], panel = args[4];
      bool directFailed = args.Length == 6 && args[5] == "tailscale";
      if (!directFailed && TryRoute(lan, port, 750, "LAN")) return 0;
      if (TryRoute(tailscale, port, 1800, "Tailscale")) return 0;
      if (directFailed && TryRoute(lan, port, 750, "LAN")) return 0;
      if (panel != lan && panel != tailscale && TryRoute(panel, port, 750, "Alternativa")) return 0;
      return 1;
    }
    SetProcessDPIAware();
    int limit = int.Parse(args[1]);
    if (args[0] == "--probe") {
      bool announced = false;
      while (true) {
        uint pid;
        IntPtr window = FindRoblox(out pid);
        RECT client;
        if (window != IntPtr.Zero && IsIconic(window)) {
          ShowWindowAsync(window, 4); // SW_SHOWNOACTIVATE
          Thread.Sleep(250);
          continue;
        }
        if (window != IntPtr.Zero && GetClientRect(window, out client)) {
          int w, h;
          CaptureSize(client.R, client.B, limit, out w, out h);
          Console.WriteLine(pid + "|" + window.ToInt64() + "|" + w + "|" + h);
          return 0;
        }
        if (!announced) {
          Console.Error.WriteLine("[3/4] Esperando una ventana visible de Roblox Player...");
          announced = true;
        }
        Thread.Sleep(500);
      }
    }

    if (args.Length != 5) return 2;
    uint pidExpected = uint.Parse(args[0]);
    IntPtr hwnd = new IntPtr(long.Parse(args[2]));
    int targetW = int.Parse(args[3]);
    int targetH = int.Parse(args[4]);

    IntPtr scrDc = GetDC(IntPtr.Zero);
    IntPtr outDc = CreateCompatibleDC(scrDc);
    BITMAPINFO bmi = new BITMAPINFO();
    bmi.biSize = 40;
    bmi.biWidth = targetW;
    bmi.biHeight = -targetH;
    bmi.biPlanes = 1;
    bmi.biBitCount = 32;
    bmi.biCompression = 0;
    IntPtr pBits;
    IntPtr outBmp = CreateDIBSection(outDc, ref bmi, 0, out pBits, IntPtr.Zero, 0);
    IntPtr oldOut = SelectObject(outDc, outBmp);
    SetStretchBltMode(outDc, 4); // HALFTONE
    SetBrushOrgEx(outDc, 0, 0, IntPtr.Zero);

    IntPtr winDc = CreateCompatibleDC(scrDc);
    IntPtr winBmp = IntPtr.Zero;
    IntPtr oldWin = IntPtr.Zero;
    int allocW = 0, allocH = 0;

    byte[] buf = new byte[targetW * targetH * 4];
    Stream stdout = Console.OpenStandardOutput();
    Stopwatch sw = Stopwatch.StartNew();
    double nextMs = 0.0;
    double lastRbxFocusSec = 0.0;
    double lastKeepAliveSec = 0.0;
    byte[] lastFrame = null;
    double lastGoodSec = 0.0;

    SetThreadExecutionState(0x80000003u); // ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED

    try {
      while (IsWindow(hwnd)) {
        uint owner;
        GetWindowThreadProcessId(hwnd, out owner);
        if (owner != pidExpected) break;

        if (IsIconic(hwnd)) {
          ShowWindowAsync(hwnd, 4); // Keep Roblox rendering without taking focus.
          Thread.Sleep(100);
          continue;
        }
        double nowSec = sw.Elapsed.TotalSeconds;
        IntPtr curFg = GetForegroundWindow();
        if (curFg == hwnd) {
          lastRbxFocusSec = nowSec;
          if ((nowSec - lastKeepAliveSec) >= 240.0) {
            SendAntiAfkPulse();
            lastKeepAliveSec = nowSec;
          }
        } else if (!IsIconic(hwnd) && (nowSec - lastKeepAliveSec) >= 240.0) {
          double unfocusedFor = nowSec - lastRbxFocusSec;
          if ((unfocusedFor >= 720.0 && GetOsIdleMs() >= 3000u) || unfocusedFor >= 960.0) {
            SetForegroundWindow(hwnd);
            Thread.Sleep(40);
            if (GetForegroundWindow() == hwnd) {
              SendAntiAfkPulse();
              Thread.Sleep(15);
              lastKeepAliveSec = nowSec;
              lastRbxFocusSec = nowSec;
            }
            if (curFg != IntPtr.Zero && curFg != hwnd && IsWindow(curFg)) {
              SetForegroundWindow(curFg);
            }
          }
        }

        bool captured = false;
        if (!IsIconic(hwnd) && IsWindowVisible(hwnd)) {
          RECT wr, cr;
          PT pt = new PT();
          if (GetWindowRect(hwnd, out wr) && GetClientRect(hwnd, out cr) && ClientToScreen(hwnd, ref pt)) {
            int ww = wr.R - wr.L, wh = wr.B - wr.T;
            int cw = cr.R, ch = cr.B;
            int x = pt.X - wr.L, y = pt.Y - wr.T;
            if (cw >= 200 && ch >= 150 && ww > 0 && wh > 0) {
              int w, h;
              CaptureSize(cw, ch, limit, out w, out h);
              if (w != targetW || h != targetH) {
                Console.Error.WriteLine("[*] Roblox cambio de tamano. Ajustando captura.");
                break;
              }
              if (ww != allocW || wh != allocH) {
                if (winBmp != IntPtr.Zero) { SelectObject(winDc, oldWin); DeleteObject(winBmp); }
                winBmp = CreateCompatibleBitmap(scrDc, ww, wh);
                if (winBmp != IntPtr.Zero) {
                  oldWin = SelectObject(winDc, winBmp);
                  allocW = ww;
                  allocH = wh;
                }
              }
              if (winBmp != IntPtr.Zero && x >= 0 && y >= 0 && x + cw <= ww && y + ch <= wh) {
                PatBlt(winDc, 0, 0, ww, wh, 0x00000042); // BLACKNESS
                captured = PrintWindow(hwnd, winDc, 2) &&
                           CopyImage(outDc, targetW, targetH, winDc, x, y, cw, ch);
                if (captured) {
                  GdiFlush();
                  Marshal.Copy(pBits, buf, 0, buf.Length);
                  captured = HasImage(buf);
                }
              }
              if (!captured && GetForegroundWindow() == hwnd) {
                IntPtr cdc = GetDC(hwnd);
                if (cdc != IntPtr.Zero) {
                  captured = CopyImage(outDc, targetW, targetH, cdc, 0, 0, cw, ch);
                  ReleaseDC(hwnd, cdc);
                  if (captured) {
                    GdiFlush();
                    Marshal.Copy(pBits, buf, 0, buf.Length);
                    captured = HasImage(buf);
                  }
                }
              }
            }
          }
        }

        if (captured) {
          lastGoodSec = nowSec;
          // Keep the last usable image while recovering from a short interruption.
          byte[] previous = lastFrame;
          lastFrame = buf;
          buf = previous ?? new byte[buf.Length];
        } else if (nowSec - lastGoodSec > 2.0) {
          Console.Error.WriteLine("[!] Roblox no entrega imagen. Restaura su ventana y dejala visible.");
          break;
        }
        if (lastFrame != null) {
          try {
            stdout.Write(lastFrame, 0, lastFrame.Length);
            stdout.Flush();
          } catch {
            break;
          }
        }

        nextMs += 1000.0 / 30.0;
        double wait = nextMs - sw.Elapsed.TotalMilliseconds;
        if (wait > 2.0) Thread.Sleep((int)wait);
        else if (wait < -150.0) nextMs = sw.Elapsed.TotalMilliseconds;
      }
    } finally {
      SetThreadExecutionState(0x80000000u);
      if (winBmp != IntPtr.Zero) { SelectObject(winDc, oldWin); DeleteObject(winBmp); }
      DeleteDC(winDc);
      SelectObject(outDc, oldOut);
      DeleteObject(outBmp);
      DeleteDC(outDc);
      ReleaseDC(IntPtr.Zero, scrDc);
    }
    return 0;
  }
}
"#;

const PS_DECODE_B64_CMD: &str = r#"powershell -NoProfile -Command "$d=Join-Path $env:LOCALAPPDATA 'Projecto9x';[IO.File]::WriteAllBytes((Join-Path $d 'p9x_grab_v8.cs'),[Convert]::FromBase64String(([IO.File]::ReadAllText((Join-Path $d 'p9x_grab_v8.b64'))-replace '\s','')))""#;

fn render_bat_internal(safe_host: &str, safe_port: u16, safe_place: &str, quality: LauncherQuality) -> String {
    let max_edge = quality.max_edge();
    let bitrate = quality.bitrate_kbps();
    let recovery_bitrate = quality.recovery_bitrate_kbps();

    let grab_cs_b64 = BASE64.encode(GRAB_CS_SOURCE.as_bytes());
    let b64_bytes = grab_cs_b64.as_bytes();

    let mut lines: Vec<String> = Vec::with_capacity(280);
    lines.extend([
        "@echo off".to_string(),
        "setlocal EnableExtensions DisableDelayedExpansion".to_string(),
        r#"pushd "%~dp0" >nul 2>&1"#.to_string(),
        "title Projecto 9x - Capturadora Roblox Privada".to_string(),
        r#"set "__COMPAT_LAYER=HIGHDPIAWARE""#.to_string(),
        r#"set "HADES_LAN=10.0.0.8""#.to_string(),
        r#"set "HADES_TAILSCALE=100.109.45.25""#.to_string(),
        format!(r#"set "PANEL_HOST={safe_host}""#),
        format!(r#"set "HADES_PORT={safe_port}""#),
        format!(r#"set "PLACE_ID={safe_place}""#),
        format!(r#"set "CAP_EDGE={max_edge}""#),
        format!(r#"set "CAP_RATE={bitrate}k""#),
        format!(r#"set "CAP_BUFFER={}k""#, bitrate * 2),
        format!(r#"set "CAP_RATE_RECOVERY={recovery_bitrate}k""#),
        format!(r#"set "CAP_BUFFER_RECOVERY={}k""#, recovery_bitrate * 2),
        r#"set "CAP_LOG=%TEMP%\p9x_capture_%RANDOM%_%RANDOM%.log""#.to_string(),
        r#"set "ROUTE_RETRY=""#.to_string(),
        "echo ======================================================".to_string(),
        "echo   Projecto 9x - Captura Exclusiva de Ventana Roblox".to_string(),
        "echo   Inicio en vivo manual en web; termina al cerrar Roblox".to_string(),
        "echo ======================================================".to_string(),
        "echo.".to_string(),
        "echo [1/4] Buscando FFmpeg...".to_string(),
        r#"set "FFMPEG_EXE=""#.to_string(),
        "call :find_ffmpeg".to_string(),
        "if defined FFMPEG_EXE goto have_ffmpeg".to_string(),
        "echo [!] FFmpeg no encontrado. Intentando instalar con winget...".to_string(),
        "winget install -e --id Gyan.FFmpeg --accept-package-agreements --accept-source-agreements".to_string(),
        "call :find_ffmpeg".to_string(),
        "if defined FFMPEG_EXE goto have_ffmpeg".to_string(),
        "echo.".to_string(),
        "echo [X] No se encontro FFmpeg automaticamente.".to_string(),
        "echo     Ejecuta en PowerShell: winget install Gyan.FFmpeg".to_string(),
        "pause".to_string(),
        "exit /b 1".to_string(),
        ":have_ffmpeg".to_string(),
        "echo [OK] FFmpeg listo.".to_string(),
        r#"set "ENC_CPU=-c:v libx264 -preset superfast -tune zerolatency -pix_fmt yuv420p -keyint_min 60 -sc_threshold 0 -x264-params repeat-headers=1""#.to_string(),
        r#"set "ENC_ARGS=%ENC_CPU%""#.to_string(),
        r#"set "ENC_VF=format=yuv420p""#.to_string(),
        r#"set "ENC_NAME=x264-CPU""#.to_string(),
        r#"set "PROBE_TS=%TEMP%\p9x_enc_probe_%RANDOM%.ts""#.to_string(),
        r#"del /f /q "%PROBE_TS%" >nul 2>&1"#.to_string(),
        r#""%FFMPEG_EXE%" -y -hide_banner -loglevel error -f lavfi -i color=c=black:s=320x240:d=0.15 -vf "format=nv12" -frames:v 3 -c:v h264_nvenc -preset p4 -tune ll -rc cbr -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -bf 0 -f mpegts "%PROBE_TS%" >nul 2>&1"#.to_string(),
        r#"call :check_probe "%PROBE_TS%""#.to_string(),
        "if not errorlevel 1 goto enc_nvenc".to_string(),
        r#"del /f /q "%PROBE_TS%" >nul 2>&1"#.to_string(),
        r#""%FFMPEG_EXE%" -y -hide_banner -loglevel error -f lavfi -i color=c=black:s=320x240:d=0.15 -vf "format=nv12" -frames:v 3 -c:v h264_qsv -look_ahead 0 -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -bf 0 -f mpegts "%PROBE_TS%" >nul 2>&1"#.to_string(),
        r#"call :check_probe "%PROBE_TS%""#.to_string(),
        "if not errorlevel 1 goto enc_qsv".to_string(),
        r#"del /f /q "%PROBE_TS%" >nul 2>&1"#.to_string(),
        r#""%FFMPEG_EXE%" -y -hide_banner -loglevel error -f lavfi -i color=c=black:s=320x240:d=0.15 -vf "format=nv12" -frames:v 3 -c:v h264_amf -usage ultralowlatency -rc cbr -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -bf 0 -f mpegts "%PROBE_TS%" >nul 2>&1"#.to_string(),
        r#"call :check_probe "%PROBE_TS%""#.to_string(),
        "if not errorlevel 1 goto enc_amf".to_string(),
        "goto enc_ready".to_string(),
        ":enc_nvenc".to_string(),
        r#"set "ENC_ARGS=-c:v h264_nvenc -preset p4 -tune ll -rc cbr""#.to_string(),
        r#"set "ENC_VF=format=nv12""#.to_string(),
        r#"set "ENC_NAME=NVIDIA-NVENC""#.to_string(),
        "goto enc_ready".to_string(),
        ":enc_qsv".to_string(),
        r#"set "ENC_ARGS=-c:v h264_qsv -look_ahead 0""#.to_string(),
        r#"set "ENC_VF=format=nv12""#.to_string(),
        r#"set "ENC_NAME=Intel-QSV""#.to_string(),
        "goto enc_ready".to_string(),
        ":enc_amf".to_string(),
        r#"set "ENC_ARGS=-c:v h264_amf -usage ultralowlatency -rc cbr""#.to_string(),
        r#"set "ENC_VF=format=nv12""#.to_string(),
        r#"set "ENC_NAME=AMD-AMF""#.to_string(),
        ":enc_ready".to_string(),
        r#"del /f /q "%PROBE_TS%" >nul 2>&1"#.to_string(),
        "echo [OK] Codificador PC: %ENC_NAME%".to_string(),
        "echo [2/4] Preparando capturador exclusivo Roblox Player [v8 + Anti-AFK]...".to_string(),
        r#"set "GRAB_DIR=%LOCALAPPDATA%\Projecto9x""#.to_string(),
        r#"set "GRAB_EXE=%GRAB_DIR%\p9x_grab_v8.exe""#.to_string(),
        r#"if exist "%GRAB_EXE%" goto have_grab"#.to_string(),
        r#"set "CSC_EXE=""#.to_string(),
        r#"if exist "%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe" set "CSC_EXE=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe""#.to_string(),
        r#"if not defined CSC_EXE if exist "%WINDIR%\Microsoft.NET\Framework\v4.0.30319\csc.exe" set "CSC_EXE=%WINDIR%\Microsoft.NET\Framework\v4.0.30319\csc.exe""#.to_string(),
        "if not defined CSC_EXE (".to_string(),
        "  echo [X] No se encontro compilador .NET Framework csc.exe.".to_string(),
        "  pause".to_string(),
        "  exit /b 1".to_string(),
        ")".to_string(),
        r#"if not exist "%GRAB_DIR%" mkdir "%GRAB_DIR%""#.to_string(),
    ]);

    for (idx, chunk) in b64_bytes.chunks(120).enumerate() {
        let chunk_str = std::str::from_utf8(chunk).expect("base64 is valid ASCII");
        let redir = if idx == 0 { ">" } else { ">>" };
        lines.push(format!(r#"{redir} "%GRAB_DIR%\p9x_grab_v8.b64" echo({chunk_str}"#));
    }

    lines.extend([
        PS_DECODE_B64_CMD.to_string(),
        r#"del /f /q "%GRAB_DIR%\p9x_grab_v8.b64" >nul 2>&1"#.to_string(),
        r#"if not exist "%GRAB_DIR%\p9x_grab_v8.cs" ("#.to_string(),
        "  echo [X] No se pudo generar el codigo fuente p9x_grab_v8.cs.".to_string(),
        "  pause".to_string(),
        "  exit /b 1".to_string(),
        ")".to_string(),
        r#""%CSC_EXE%" /nologo /optimize+ /reference:System.Core.dll /out:"%GRAB_EXE%" "%GRAB_DIR%\p9x_grab_v8.cs""#.to_string(),
        "if errorlevel 1 (".to_string(),
        "  echo [X] Error compilando capturador de ventana.".to_string(),
        "  pause".to_string(),
        "  exit /b 1".to_string(),
        ")".to_string(),
        ":have_grab".to_string(),
        "echo [OK] Capturador exclusivo listo [solo Roblox Player + Anti-AFK].".to_string(),
        "echo.".to_string(),
        ":capture_loop".to_string(),
        r#"set "RBX_PID=""#.to_string(),
        r#"pushd "%GRAB_DIR%""#.to_string(),
        r#"for /f "tokens=1-4 delims=|" %%A in ('p9x_grab_v8.exe --probe %CAP_EDGE%') do (set "RBX_PID=%%A"&set "RBX_HWND=%%B"&set "CAP_W=%%C"&set "CAP_H=%%D")"#.to_string(),
        "popd".to_string(),
        "if not defined RBX_PID exit /b 0".to_string(),
        r#"set "HADES_HOST=""#.to_string(),
        r#"pushd "%GRAB_DIR%""#.to_string(),
        r#"for /f "tokens=1,2 delims=|" %%A in ('p9x_grab_v8.exe --route %HADES_PORT% %HADES_LAN% %HADES_TAILSCALE% %PANEL_HOST% %ROUTE_RETRY%') do (set "HADES_HOST=%%A"&set "HADES_ROUTE=%%B")"#.to_string(),
        "popd".to_string(),
        r#"set "SEND_RATE=%CAP_RATE%""#.to_string(),
        r#"set "SEND_BUFFER=%CAP_BUFFER%""#.to_string(),
        r#"if "%HADES_ROUTE%"=="Tailscale" goto use_recovery_rate"#.to_string(),
        "if not defined ROUTE_RETRY goto route_ready".to_string(),
        ":use_recovery_rate".to_string(),
        r#"set "SEND_RATE=%CAP_RATE_RECOVERY%""#.to_string(),
        r#"set "SEND_BUFFER=%CAP_BUFFER_RECOVERY%""#.to_string(),
        ":route_ready".to_string(),
        r#"set "ROUTE_RETRY=""#.to_string(),
        "if not defined HADES_HOST goto route_unavailable".to_string(),
        "echo [4/4] Roblox Player %CAP_W%x%CAP_H% por %HADES_ROUTE%: %HADES_HOST%:%HADES_PORT% [%SEND_RATE%]".to_string(),
        r#"echo [*] Pulsa "Poner Roblox en Vivo" en el panel cuando la captura aparezca conectada."#.to_string(),
        r#""%GRAB_EXE%" %RBX_PID% %CAP_EDGE% %RBX_HWND% %CAP_W% %CAP_H% | "%FFMPEG_EXE%" -hide_banner -loglevel error -f rawvideo -pixel_format bgra -video_size %CAP_W%x%CAP_H% -framerate 30 -i pipe:0 -vf "%ENC_VF%,setsar=1" %ENC_ARGS% -b:v %SEND_RATE% -maxrate %SEND_RATE% -bufsize %SEND_BUFFER% -g 60 -bf 0 -force_key_frames "expr:gte(t,n_forced*2)" -bsf:v dump_extra=freq=keyframe -rw_timeout 4500000 -mpegts_flags +resend_headers -muxdelay 0 -f mpegts "tcp://%HADES_HOST%:%HADES_PORT%?tcp_nodelay=1&timeout=4500000" 2>"%CAP_LOG%""#.to_string(),
        r#"set "CAP_EXIT=%ERRORLEVEL%""#.to_string(),
        r#"set "NETWORK_ERROR=""#.to_string(),
        r#"if exist "%CAP_LOG%" ("#.to_string(),
        r#"  type "%CAP_LOG%""#.to_string(),
        r#"  findstr /I /L /C:"tcp://" /C:"Broken pipe" /C:"Error submitting a packet to the muxer" /C:"Connection reset" /C:"timed out" "%CAP_LOG%" >nul && set "NETWORK_ERROR=1""#.to_string(),
        r#"  del /q "%CAP_LOG%""#.to_string(),
        ")".to_string(),
        "call :roblox_running".to_string(),
        "if errorlevel 1 goto roblox_closed".to_string(),
        "if defined NETWORK_ERROR goto route_interrupted".to_string(),
        r#"if "%CAP_EXIT%"=="0" goto capture_retry_wait"#.to_string(),
        r#"if "%ENC_NAME%"=="x264-CPU" goto capture_retry_wait"#.to_string(),
        "echo [!] Cambiando encoder %ENC_NAME% a respaldo x264-CPU estable...".to_string(),
        r#"set "ENC_ARGS=%ENC_CPU%""#.to_string(),
        r#"set "ENC_VF=format=yuv420p""#.to_string(),
        r#"set "ENC_NAME=x264-CPU""#.to_string(),
        "goto capture_retry_wait".to_string(),
        ":route_interrupted".to_string(),
        r#"if "%HADES_ROUTE%"=="LAN" set "ROUTE_RETRY=tailscale""#.to_string(),
        "goto capture_retry_wait".to_string(),
        ":route_unavailable".to_string(),
        "echo [!] HADES no responde por LAN ni por Tailscale.".to_string(),
        "call :roblox_running".to_string(),
        "if errorlevel 1 goto roblox_closed".to_string(),
        ":capture_retry_wait".to_string(),
        "echo [!] Conexion pausada mientras Roblox sigue abierto. Reintentando en 2s...".to_string(),
        "ping -n 3 127.0.0.1 >nul".to_string(),
        "goto capture_loop".to_string(),
        ":roblox_closed".to_string(),
        "echo.".to_string(),
        "echo [OK] Roblox cerrado. Captura finalizada correctamente.".to_string(),
        "ping -n 3 127.0.0.1 >nul".to_string(),
        "exit /b 0".to_string(),
        ":roblox_running".to_string(),
        r#"tasklist /NH /FI "PID eq %RBX_PID%" 2>nul | findstr /B /I /C:"RobloxPlayerBeta.exe " >nul"#.to_string(),
        "exit /b %ERRORLEVEL%".to_string(),
        ":check_probe".to_string(),
        r#"if not exist "%~1" exit /b 1"#.to_string(),
        r#"for %%I in ("%~1") do if %%~zI GTR 256 exit /b 0"#.to_string(),
        "exit /b 1".to_string(),
        ":find_ffmpeg".to_string(),
        r#"for /f "delims=" %%F in ('where ffmpeg 2^>nul') do if not defined FFMPEG_EXE set "FFMPEG_EXE=%%F""#.to_string(),
        r#"if not defined FFMPEG_EXE if exist "%LOCALAPPDATA%\Microsoft\WinGet\Links\ffmpeg.exe" set "FFMPEG_EXE=%LOCALAPPDATA%\Microsoft\WinGet\Links\ffmpeg.exe""#.to_string(),
        r#"if not defined FFMPEG_EXE if exist "C:\ffmpeg\bin\ffmpeg.exe" set "FFMPEG_EXE=C:\ffmpeg\bin\ffmpeg.exe""#.to_string(),
        r#"if not defined FFMPEG_EXE if exist "C:\Program Files\ffmpeg\bin\ffmpeg.exe" set "FFMPEG_EXE=C:\Program Files\ffmpeg\bin\ffmpeg.exe""#.to_string(),
        r#"if not defined FFMPEG_EXE if exist "%LOCALAPPDATA%\Microsoft\WinGet\Packages" for /r "%LOCALAPPDATA%\Microsoft\WinGet\Packages" %%F in (ffmpeg.exe) do if not defined FFMPEG_EXE set "FFMPEG_EXE=%%F""#.to_string(),
        "exit /b 0".to_string(),
        String::new(),
    ]);

    lines.join("\r\n")
}

/// Generates the exclusive Roblox window-capture Windows `.bat` launcher script
/// with GPU encoder detection and low-latency MPEG-TS output.
/// Byte-for-byte mirror of `windows_launcher.js::buildWindowsLauncherBat`.
pub fn build_windows_launcher_bat(
    host_ip: &str,
    ingest_port: u16,
    place_id: &str,
    quality: Option<&str>,
) -> String {
    let safe_host = sanitize_host_legacy(host_ip);
    let safe_port = if ingest_port == 0 {
        DEFAULT_LAUNCHER_PORT
    } else {
        ingest_port
    };
    let safe_place = sanitize_place_legacy(place_id);
    let quality = LauncherQuality::from_legacy(quality);
    render_bat_internal(&safe_host, safe_port, &safe_place, quality)
}

/// Strictly validates options (rejecting batch injection characters) and renders the `.bat`.
pub fn render_windows_launcher_bat(options: &WindowsLauncherOptions) -> P9xResult<String> {
    options.validate()?;
    Ok(render_bat_internal(
        &options.host,
        options.port,
        &options.place_id,
        options.quality,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha256_hex(input: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(input.as_bytes());
        hex::encode(hasher.finalize())
    }

    #[test]
    fn parity_matches_node_windows_launcher_byte_for_byte() {
        // Oracles captured directly from `windows_launcher.js::buildWindowsLauncherBat`.
        let default_bat = build_windows_launcher_bat(
            "10.0.0.8",
            19550,
            "109216433193290",
            Some("720p30"),
        );
        assert_eq!(default_bat.len(), 34866);
        assert_eq!(
            sha256_hex(&default_bat),
            "7c4b86ec1a9282cb7e2704d556592be4fd276763e573ec97c5b052d68a5bda82"
        );

        let bat_1080 = build_windows_launcher_bat(
            "10.0.0.3",
            19550,
            "109216433193290",
            Some("1080p30"),
        );
        assert_eq!(bat_1080.len(), 34867);
        assert_eq!(
            sha256_hex(&bat_1080),
            "767a21b8d3f7d89dfcd7c4b7699bb5a82fea4a11f301a3c145042ddc8b727d90"
        );

        let bat_480 = build_windows_launcher_bat(
            "100.109.45.25",
            19551,
            "999888777",
            Some("480p30"),
        );
        assert_eq!(bat_480.len(), 34864);
        assert_eq!(
            sha256_hex(&bat_480),
            "992f0d8d989a1712139f98672a78f4a2db4ccae9068f11e0d5a884ed1503c350"
        );

        let bat_dirty = build_windows_launcher_bat("10.0.0.8&calc", 0, "abc123def", None);
        assert_eq!(bat_dirty.len(), 34858);
        assert_eq!(
            sha256_hex(&bat_dirty),
            "fa28a3343c7dade25aa4a3fe508899db51c21827149e38f1bebc1bc490bf6f83"
        );
    }

    #[test]
    fn bat_uses_crlf_respects_cmd_line_limit_and_decodes_valid_csharp() {
        let bat = render_windows_launcher_bat(&WindowsLauncherOptions::default()).expect("render");
        assert!(bat.ends_with("\r\n"));
        let stripped = bat.replace("\r\n", "");
        assert!(!stripped.contains('\n'), "No bare LF allowed in .bat");

        let lines: Vec<&str> = bat.split("\r\n").collect();
        assert!(
            lines.iter().all(|l| l.len() <= 2048),
            "Every .bat line must be <= 2048 chars for cmd.exe safety"
        );

        let b64_joined: String = lines
            .iter()
            .filter_map(|line| {
                line.strip_prefix(r#"> "%GRAB_DIR%\p9x_grab_v8.b64" echo("#)
                    .or_else(|| line.strip_prefix(r#">> "%GRAB_DIR%\p9x_grab_v8.b64" echo("#))
            })
            .collect();
        let decoded = String::from_utf8(BASE64.decode(b64_joined).expect("base64")).expect("utf8");
        assert_eq!(decoded, GRAB_CS_SOURCE);
        assert!(decoded.contains("public class P9xGrab"));
        assert!(decoded.contains(r#"GetProcessesByName("RobloxPlayerBeta")"#));
        assert!(!decoded.contains(r#"GetProcessesByName("RobloxStudioBeta")"#));
        assert!(decoded.contains("SendAntiAfkPulse"));
        assert!(decoded.contains("ShowWindowAsync(hwnd, 4)"));
    }

    #[test]
    fn strict_renderer_rejects_batch_injection_and_invalid_params() {
        for bad_host in [
            "",
            "10.0.0.8&calc.exe",
            "10.0.0.8|whoami",
            "10.0.0.8>out.txt",
            "10.0.0.8%PATH%",
            "10.0.0.8^&dir",
            "10.0.0.8\r\necho pwned",
            "10.0.0.8 \"quoted\"",
        ] {
            let opts = WindowsLauncherOptions {
                host: bad_host.to_string(),
                ..Default::default()
            };
            assert!(
                render_windows_launcher_bat(&opts).is_err(),
                "Expected bad host '{bad_host}' to be rejected"
            );
        }

        assert!(render_windows_launcher_bat(&WindowsLauncherOptions {
            port: 0,
            ..Default::default()
        })
        .is_err());

        assert!(render_windows_launcher_bat(&WindowsLauncherOptions {
            place_id: "123&calc".to_string(),
            ..Default::default()
        })
        .is_err());

        assert!(LauncherQuality::parse_strict(Some("4k60")).is_err());
        assert!(LauncherQuality::parse_strict(Some("720p30&calc")).is_err());
        assert_eq!(
            LauncherQuality::parse_strict(None).unwrap(),
            LauncherQuality::P720
        );
        assert_eq!(
            LauncherQuality::parse_strict(Some("1080p30")).unwrap(),
            LauncherQuality::P1080
        );
    }
}
