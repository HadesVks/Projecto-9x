/**
 * Builds the exclusive Roblox window-capture Windows launcher batch script (.bat)
 * with GPU encoder detection and low-latency MPEG-TS output.
 */
export function buildWindowsLauncherBat(hostIp = '10.0.0.8', ingestPort = 19550, placeId = '109216433193290', options = {}) {
  const safeHost = String(hostIp || '10.0.0.8').replace(/[^a-zA-Z0-9._-]/g, '') || '10.0.0.8';
  const safePort = Math.max(1, Math.min(65535, Number(ingestPort) || 19550));
  const safePlace = String(placeId || '109216433193290').replace(/[^0-9]/g, '') || '109216433193290';
  const quality = options.quality;
  const maxEdge = quality === '1080p30' ? 1920 : (quality === '480p30' ? 854 : 1280);
  const bitrate = quality === '1080p30' ? 6000 : (quality === '480p30' ? 2000 : 3500);
  const recoveryBitrate = quality === '1080p30' ? 4500 : (quality === '480p30' ? 1500 : 2500);

  const grabCs = `using System;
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
`;

  const grabCsB64 = Buffer.from(grabCs, 'utf8').toString('base64');
  const b64Chunks = grabCsB64.match(/.{1,120}/g) || [grabCsB64];
  const writeB64Lines = b64Chunks.map((chunk, idx) =>
    `${idx === 0 ? '>' : '>>'} "%GRAB_DIR%\\p9x_grab_v8.b64" echo(${chunk}`
  );
  const psDecodeB64Cmd =
    'powershell -NoProfile -Command "$d=Join-Path $env:LOCALAPPDATA \'Projecto9x\';[IO.File]::WriteAllBytes((Join-Path $d \'p9x_grab_v8.cs\'),[Convert]::FromBase64String(([IO.File]::ReadAllText((Join-Path $d \'p9x_grab_v8.b64\'))-replace \'\\s\',\'\')))"';

  const lines = [
    '@echo off',
    'setlocal EnableExtensions DisableDelayedExpansion',
    'pushd "%~dp0" >nul 2>&1',
    'title Projecto 9x - Capturadora Roblox Privada',
    'set "__COMPAT_LAYER=HIGHDPIAWARE"',
    'set "HADES_LAN=10.0.0.8"',
    'set "HADES_TAILSCALE=100.109.45.25"',
    `set "PANEL_HOST=${safeHost}"`,
    `set "HADES_PORT=${safePort}"`,
    `set "PLACE_ID=${safePlace}"`,
    `set "CAP_EDGE=${maxEdge}"`,
    `set "CAP_RATE=${bitrate}k"`,
    `set "CAP_BUFFER=${bitrate * 2}k"`,
    `set "CAP_RATE_RECOVERY=${recoveryBitrate}k"`,
    `set "CAP_BUFFER_RECOVERY=${recoveryBitrate * 2}k"`,
    'set "CAP_LOG=%TEMP%\\p9x_capture_%RANDOM%_%RANDOM%.log"',
    'set "ROUTE_RETRY="',
    'echo ======================================================',
    'echo   Projecto 9x - Captura Exclusiva de Ventana Roblox',
    'echo   Inicio en vivo manual en web; termina al cerrar Roblox',
    'echo ======================================================',
    'echo.',
    'echo [1/4] Buscando FFmpeg...',
    'set "FFMPEG_EXE="',
    'call :find_ffmpeg',
    'if defined FFMPEG_EXE goto have_ffmpeg',
    'echo [!] FFmpeg no encontrado. Intentando instalar con winget...',
    'winget install -e --id Gyan.FFmpeg --accept-package-agreements --accept-source-agreements',
    'call :find_ffmpeg',
    'if defined FFMPEG_EXE goto have_ffmpeg',
    'echo.',
    'echo [X] No se encontro FFmpeg automaticamente.',
    'echo     Ejecuta en PowerShell: winget install Gyan.FFmpeg',
    'pause',
    'exit /b 1',
    ':have_ffmpeg',
    'echo [OK] FFmpeg listo.',
    'set "ENC_CPU=-c:v libx264 -preset superfast -tune zerolatency -pix_fmt yuv420p -keyint_min 60 -sc_threshold 0 -x264-params repeat-headers=1"',
    'set "ENC_ARGS=%ENC_CPU%"',
    'set "ENC_VF=format=yuv420p"',
    'set "ENC_NAME=x264-CPU"',
    'set "PROBE_TS=%TEMP%\\p9x_enc_probe_%RANDOM%.ts"',
    'del /f /q "%PROBE_TS%" >nul 2>&1',
    '"%FFMPEG_EXE%" -y -hide_banner -loglevel error -f lavfi -i color=c=black:s=320x240:d=0.15 -vf "format=nv12" -frames:v 3 -c:v h264_nvenc -preset p4 -tune ll -rc cbr -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -bf 0 -f mpegts "%PROBE_TS%" >nul 2>&1',
    'call :check_probe "%PROBE_TS%"',
    'if not errorlevel 1 goto enc_nvenc',
    'del /f /q "%PROBE_TS%" >nul 2>&1',
    '"%FFMPEG_EXE%" -y -hide_banner -loglevel error -f lavfi -i color=c=black:s=320x240:d=0.15 -vf "format=nv12" -frames:v 3 -c:v h264_qsv -look_ahead 0 -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -bf 0 -f mpegts "%PROBE_TS%" >nul 2>&1',
    'call :check_probe "%PROBE_TS%"',
    'if not errorlevel 1 goto enc_qsv',
    'del /f /q "%PROBE_TS%" >nul 2>&1',
    '"%FFMPEG_EXE%" -y -hide_banner -loglevel error -f lavfi -i color=c=black:s=320x240:d=0.15 -vf "format=nv12" -frames:v 3 -c:v h264_amf -usage ultralowlatency -rc cbr -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -bf 0 -f mpegts "%PROBE_TS%" >nul 2>&1',
    'call :check_probe "%PROBE_TS%"',
    'if not errorlevel 1 goto enc_amf',
    'goto enc_ready',
    ':enc_nvenc',
    'set "ENC_ARGS=-c:v h264_nvenc -preset p4 -tune ll -rc cbr"',
    'set "ENC_VF=format=nv12"',
    'set "ENC_NAME=NVIDIA-NVENC"',
    'goto enc_ready',
    ':enc_qsv',
    'set "ENC_ARGS=-c:v h264_qsv -look_ahead 0"',
    'set "ENC_VF=format=nv12"',
    'set "ENC_NAME=Intel-QSV"',
    'goto enc_ready',
    ':enc_amf',
    'set "ENC_ARGS=-c:v h264_amf -usage ultralowlatency -rc cbr"',
    'set "ENC_VF=format=nv12"',
    'set "ENC_NAME=AMD-AMF"',
    ':enc_ready',
    'del /f /q "%PROBE_TS%" >nul 2>&1',
    'echo [OK] Codificador PC: %ENC_NAME%',
    'echo [2/4] Preparando capturador exclusivo Roblox Player [v8 + Anti-AFK]...',
    'set "GRAB_DIR=%LOCALAPPDATA%\\Projecto9x"',
    'set "GRAB_EXE=%GRAB_DIR%\\p9x_grab_v8.exe"',
    'if exist "%GRAB_EXE%" goto have_grab',
    'set "CSC_EXE="',
    'if exist "%WINDIR%\\Microsoft.NET\\Framework64\\v4.0.30319\\csc.exe" set "CSC_EXE=%WINDIR%\\Microsoft.NET\\Framework64\\v4.0.30319\\csc.exe"',
    'if not defined CSC_EXE if exist "%WINDIR%\\Microsoft.NET\\Framework\\v4.0.30319\\csc.exe" set "CSC_EXE=%WINDIR%\\Microsoft.NET\\Framework\\v4.0.30319\\csc.exe"',
    'if not defined CSC_EXE (',
    '  echo [X] No se encontro compilador .NET Framework csc.exe.',
    '  pause',
    '  exit /b 1',
    ')',
    'if not exist "%GRAB_DIR%" mkdir "%GRAB_DIR%"',
    ...writeB64Lines,
    psDecodeB64Cmd,
    'del /f /q "%GRAB_DIR%\\p9x_grab_v8.b64" >nul 2>&1',
    'if not exist "%GRAB_DIR%\\p9x_grab_v8.cs" (',
    '  echo [X] No se pudo generar el codigo fuente p9x_grab_v8.cs.',
    '  pause',
    '  exit /b 1',
    ')',
    '"%CSC_EXE%" /nologo /optimize+ /reference:System.Core.dll /out:"%GRAB_EXE%" "%GRAB_DIR%\\p9x_grab_v8.cs"',
    'if errorlevel 1 (',
    '  echo [X] Error compilando capturador de ventana.',
    '  pause',
    '  exit /b 1',
    ')',
    ':have_grab',
    'echo [OK] Capturador exclusivo listo [solo Roblox Player + Anti-AFK].',
    'echo.',
    ':capture_loop',
    'set "RBX_PID="',
    'pushd "%GRAB_DIR%"',
    `for /f "tokens=1-4 delims=|" %%A in ('p9x_grab_v8.exe --probe %CAP_EDGE%') do (set "RBX_PID=%%A"&set "RBX_HWND=%%B"&set "CAP_W=%%C"&set "CAP_H=%%D")`,
    'popd',
    'if not defined RBX_PID exit /b 0',
    'set "HADES_HOST="',
    'pushd "%GRAB_DIR%"',
    `for /f "tokens=1,2 delims=|" %%A in ('p9x_grab_v8.exe --route %HADES_PORT% %HADES_LAN% %HADES_TAILSCALE% %PANEL_HOST% %ROUTE_RETRY%') do (set "HADES_HOST=%%A"&set "HADES_ROUTE=%%B")`,
    'popd',
    'set "SEND_RATE=%CAP_RATE%"',
    'set "SEND_BUFFER=%CAP_BUFFER%"',
    'if "%HADES_ROUTE%"=="Tailscale" goto use_recovery_rate',
    'if not defined ROUTE_RETRY goto route_ready',
    ':use_recovery_rate',
    'set "SEND_RATE=%CAP_RATE_RECOVERY%"',
    'set "SEND_BUFFER=%CAP_BUFFER_RECOVERY%"',
    ':route_ready',
    'set "ROUTE_RETRY="',
    'if not defined HADES_HOST goto route_unavailable',
    'echo [4/4] Roblox Player %CAP_W%x%CAP_H% por %HADES_ROUTE%: %HADES_HOST%:%HADES_PORT% [%SEND_RATE%]',
    'echo [*] Pulsa "Poner Roblox en Vivo" en el panel cuando la captura aparezca conectada.',
    `"%GRAB_EXE%" %RBX_PID% %CAP_EDGE% %RBX_HWND% %CAP_W% %CAP_H% | "%FFMPEG_EXE%" -hide_banner -loglevel error -f rawvideo -pixel_format bgra -video_size %CAP_W%x%CAP_H% -framerate 30 -i pipe:0 -vf "%ENC_VF%,setsar=1" %ENC_ARGS% -b:v %SEND_RATE% -maxrate %SEND_RATE% -bufsize %SEND_BUFFER% -g 60 -bf 0 -force_key_frames "expr:gte(t,n_forced*2)" -bsf:v dump_extra=freq=keyframe -rw_timeout 4500000 -mpegts_flags +resend_headers -muxdelay 0 -f mpegts "tcp://%HADES_HOST%:%HADES_PORT%?tcp_nodelay=1&timeout=4500000" 2>"%CAP_LOG%"`,
    'set "CAP_EXIT=%ERRORLEVEL%"',
    'set "NETWORK_ERROR="',
    'if exist "%CAP_LOG%" (',
    '  type "%CAP_LOG%"',
    '  findstr /I /L /C:"tcp://" /C:"Broken pipe" /C:"Error submitting a packet to the muxer" /C:"Connection reset" /C:"timed out" "%CAP_LOG%" >nul && set "NETWORK_ERROR=1"',
    '  del /q "%CAP_LOG%"',
    ')',
    'call :roblox_running',
    'if errorlevel 1 goto roblox_closed',
    'if defined NETWORK_ERROR goto route_interrupted',
    'if "%CAP_EXIT%"=="0" goto capture_retry_wait',
    'if "%ENC_NAME%"=="x264-CPU" goto capture_retry_wait',
    'echo [!] Cambiando encoder %ENC_NAME% a respaldo x264-CPU estable...',
    'set "ENC_ARGS=%ENC_CPU%"',
    'set "ENC_VF=format=yuv420p"',
    'set "ENC_NAME=x264-CPU"',
    'goto capture_retry_wait',
    ':route_interrupted',
    'if "%HADES_ROUTE%"=="LAN" set "ROUTE_RETRY=tailscale"',
    'goto capture_retry_wait',
    ':route_unavailable',
    'echo [!] HADES no responde por LAN ni por Tailscale.',
    'call :roblox_running',
    'if errorlevel 1 goto roblox_closed',
    ':capture_retry_wait',
    'echo [!] Conexion pausada mientras Roblox sigue abierto. Reintentando en 2s...',
    'ping -n 3 127.0.0.1 >nul',
    'goto capture_loop',
    ':roblox_closed',
    'echo.',
    'echo [OK] Roblox cerrado. Captura finalizada correctamente.',
    'ping -n 3 127.0.0.1 >nul',
    'exit /b 0',
    ':roblox_running',
    'tasklist /NH /FI "PID eq %RBX_PID%" 2>nul | findstr /B /I /C:"RobloxPlayerBeta.exe " >nul',
    'exit /b %ERRORLEVEL%',
    ':check_probe',
    'if not exist "%~1" exit /b 1',
    'for %%I in ("%~1") do if %%~zI GTR 256 exit /b 0',
    'exit /b 1',
    ':find_ffmpeg',
    'for /f "delims=" %%F in (\'where ffmpeg 2^>nul\') do if not defined FFMPEG_EXE set "FFMPEG_EXE=%%F"',
    'if not defined FFMPEG_EXE if exist "%LOCALAPPDATA%\\Microsoft\\WinGet\\Links\\ffmpeg.exe" set "FFMPEG_EXE=%LOCALAPPDATA%\\Microsoft\\WinGet\\Links\\ffmpeg.exe"',
    'if not defined FFMPEG_EXE if exist "C:\\ffmpeg\\bin\\ffmpeg.exe" set "FFMPEG_EXE=C:\\ffmpeg\\bin\\ffmpeg.exe"',
    'if not defined FFMPEG_EXE if exist "C:\\Program Files\\ffmpeg\\bin\\ffmpeg.exe" set "FFMPEG_EXE=C:\\Program Files\\ffmpeg\\bin\\ffmpeg.exe"',
    'if not defined FFMPEG_EXE if exist "%LOCALAPPDATA%\\Microsoft\\WinGet\\Packages" for /r "%LOCALAPPDATA%\\Microsoft\\WinGet\\Packages" %%F in (ffmpeg.exe) do if not defined FFMPEG_EXE set "FFMPEG_EXE=%%F"',
    'exit /b 0',
    ''
  ];
  return lines.join('\r\n');
}
