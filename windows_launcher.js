/**
 * Builds the exclusive Roblox window-capture Windows launcher batch script (.bat)
 * with optional center 9:16 portrait crop, GPU encoder detection, and low-latency MPEG-TS output.
 */
export function buildWindowsLauncherBat(hostIp = '10.0.0.3', ingestPort = 19550, placeId = '109216433193290', options = {}) {
  const safeHost = String(hostIp || '10.0.0.3').replace(/[^a-zA-Z0-9._-]/g, '') || '10.0.0.3';
  const safePort = Math.max(1, Math.min(65535, Number(ingestPort) || 19550));
  const safePlace = String(placeId || '109216433193290').replace(/[^0-9]/g, '') || '109216433193290';
  const layout = ['vertical_letterbox', 'vertical_crop', 'vertical_blur', 'horizontal'].includes(options.layout) ? options.layout : 'vertical_letterbox';
  const quality = ['480p30', '720p30', '1080p30'].includes(options.quality) ? options.quality : '720p30';
  const crop916 = layout === 'vertical_crop';
  const targetDim = quality === '1080p30'
    ? { w: 1080, h: 1920 }
    : (quality === '480p30' ? { w: 480, h: 854 } : { w: 720, h: 1280 });

  const grabCs = `using System;
using System.Diagnostics;
using System.IO;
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
  [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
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
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr dst, int x, int y, int cx, int cy, IntPtr src, int x1, int y1, int rop);
  [DllImport("gdi32.dll")] static extern bool StretchBlt(IntPtr dst, int xd, int yd, int wd, int hd, IntPtr src, int xs, int ys, int ws, int hs, int rop);
  [DllImport("gdi32.dll")] static extern int SetStretchBltMode(IntPtr hdc, int mode);

  static Process FindRoblox() {
    // Solo RobloxPlayerBeta: nunca capturar ni enviar Anti-AFK a RobloxStudioBeta aunque esté abierto
    Process[] list = Process.GetProcessesByName("RobloxPlayerBeta");
    for (int j = 0; j < list.Length; j++) {
      Process p = list[j];
      try {
        if (p.MainWindowHandle != IntPtr.Zero && !string.IsNullOrEmpty(p.MainWindowTitle)) {
          RECT cr;
          if (!IsIconic(p.MainWindowHandle) && GetClientRect(p.MainWindowHandle, out cr)) {
            if ((cr.R - cr.L) >= 200 && (cr.B - cr.T) >= 150) return p;
          }
        }
      } catch {}
    }
    return null;
  }

  static int Main(string[] args) {
    SetProcessDPIAware();
    if (args.Length > 0 && args[0] == "--probe") {
      bool probeCrop916 = args.Length > 1 && args[1] == "--crop916";
      int reqW = (probeCrop916 && args.Length > 2) ? int.Parse(args[2]) : 720;
      int reqH = (probeCrop916 && args.Length > 3) ? int.Parse(args[3]) : 1280;
      bool announced = false;
      while (true) {
        Process p = FindRoblox();
        if (p != null) {
          RECT cr;
          GetClientRect(p.MainWindowHandle, out cr);
          int cw = cr.R - cr.L;
          int ch = cr.B - cr.T;
          int outW = probeCrop916 ? reqW : (cw > 1280 ? 1280 : cw);
          int outH = probeCrop916 ? reqH : (cw > 1280 ? (int)Math.Round(ch * (1280.0 / cw)) : ch);
          outW -= (outW % 2);
          outH -= (outH % 2);
          if (cw >= 200 && ch >= 150 && outW >= 200 && outH >= 150) {
            string ttl = p.MainWindowTitle.Trim().Replace("|", " ");
            Console.WriteLine(p.Id + "|" + outW + "|" + outH + "|" + ttl);
            return 0;
          }
        }
        if (!announced) {
          Console.Error.WriteLine("[3/4] Esperando Roblox Player [Studio abierto no interfiere]...");
          announced = true;
        }
        Thread.Sleep(500);
      }
    }

    if (args.Length < 3) return 2;
    int pid = int.Parse(args[0]);
    int targetW = int.Parse(args[1]);
    int targetH = int.Parse(args[2]);
    bool crop916 = (args.Length > 3 && args[3] == "--crop916");
    Process proc;
    try { proc = Process.GetProcessById(pid); } catch { return 0; }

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
    SetStretchBltMode(outDc, 3);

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
    bool forceClientDc = false;
    bool verifiedNonBlack = false;
    int probeFrames = 0;
    const int SRCCOPY = 0x00CC0020;

    SetThreadExecutionState(0x80000003u); // ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED

    try {
      while (!proc.HasExited) {
        IntPtr hwnd = IntPtr.Zero;
        try { hwnd = proc.MainWindowHandle; } catch { break; }
        if (hwnd == IntPtr.Zero || !IsWindow(hwnd)) break;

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

        if (!IsIconic(hwnd)) {
          RECT wr, cr;
          PT pt = new PT(); pt.X = 0; pt.Y = 0;
          if (GetWindowRect(hwnd, out wr) && GetClientRect(hwnd, out cr) && ClientToScreen(hwnd, ref pt)) {
            int ww = wr.R - wr.L;
            int wh = wr.B - wr.T;
            int cw = cr.R - cr.L;
            int ch = cr.B - cr.T;
            int offX = pt.X - wr.L;
            int offY = pt.Y - wr.T;
            if (cw >= 160 && ch >= 120 && ww > 0 && wh > 0) {
              int srcW = cw;
              int srcH = ch;
              int srcRelX = 0;
              int srcRelY = 0;
              if (crop916) {
                int fitW = Math.Min(cw, (int)Math.Floor(ch * 9.0 / 16.0));
                fitW -= (fitW % 2);
                int fitH = Math.Min(ch, (int)Math.Floor(fitW * 16.0 / 9.0));
                fitH -= (fitH % 2);
                if (fitW >= 120 && fitH >= 160) {
                  srcW = fitW;
                  srcH = fitH;
                  srcRelX = (cw - srcW) / 2;
                  srcRelY = (ch - srcH) / 2;
                }
              }
              if (!forceClientDc) {
                if (ww != allocW || wh != allocH) {
                  if (winBmp != IntPtr.Zero) { SelectObject(winDc, oldWin); DeleteObject(winBmp); }
                  winBmp = CreateCompatibleBitmap(scrDc, ww, wh);
                  oldWin = SelectObject(winDc, winBmp);
                  allocW = ww; allocH = wh;
                }
                if (PrintWindow(hwnd, winDc, 2)) {
                  int sx = offX + srcRelX;
                  int sy = offY + srcRelY;
                  if (srcW == targetW && srcH == targetH) {
                    BitBlt(outDc, 0, 0, targetW, targetH, winDc, sx, sy, SRCCOPY);
                  } else {
                    StretchBlt(outDc, 0, 0, targetW, targetH, winDc, sx, sy, srcW, srcH, SRCCOPY);
                  }
                  Marshal.Copy(pBits, buf, 0, buf.Length);
                  if (!verifiedNonBlack) {
                    bool anyColor = false;
                    int step = Math.Max(4, (buf.Length / 4 / 24) * 4);
                    for (int k = 0; k + 2 < buf.Length; k += step) {
                      if (buf[k] != 0 || buf[k + 1] != 0 || buf[k + 2] != 0) { anyColor = true; break; }
                    }
                    if (anyColor) {
                      verifiedNonBlack = true;
                    } else if (GetForegroundWindow() == hwnd) {
                      probeFrames++;
                      if (probeFrames >= 8) forceClientDc = true;
                    }
                  }
                }
              }
              if (forceClientDc && GetForegroundWindow() == hwnd) {
                IntPtr cdc = GetDC(hwnd);
                if (cdc != IntPtr.Zero) {
                  if (srcW == targetW && srcH == targetH) BitBlt(outDc, 0, 0, targetW, targetH, cdc, srcRelX, srcRelY, SRCCOPY);
                  else StretchBlt(outDc, 0, 0, targetW, targetH, cdc, srcRelX, srcRelY, srcW, srcH, SRCCOPY);
                  ReleaseDC(hwnd, cdc);
                  Marshal.Copy(pBits, buf, 0, buf.Length);
                }
              }
            }
          }
        }

        try {
          stdout.Write(buf, 0, buf.Length);
          stdout.Flush();
        } catch {
          break;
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
    `${idx === 0 ? '>' : '>>'} "%GRAB_DIR%\\p9x_grab_v5.b64" echo(${chunk}`
  );
  const psDecodeB64Cmd =
    'powershell -NoProfile -Command "$d=Join-Path $env:LOCALAPPDATA \'Projecto9x\';[IO.File]::WriteAllBytes((Join-Path $d \'p9x_grab_v5.cs\'),[Convert]::FromBase64String(([IO.File]::ReadAllText((Join-Path $d \'p9x_grab_v5.b64\'))-replace \'\\s\',\'\')))"';

  const routeIps = Array.from(new Set(['10.0.0.3', '100.109.45.25', safeHost]));
  const psIpList = routeIps.map((ip) => `"${ip}"`).join(',');
  let psRoute = `foreach($ip in @(${psIpList})){try{$c=New-Object Net.Sockets.TcpClient;$ar=$c.BeginConnect($ip,${safePort},$null,$null);if($ar.AsyncWaitHandle.WaitOne(450,$false)){$c.EndConnect($ar);$c.Close();Write-Output $ip;exit}$c.Close()}catch{}};Write-Output "${safeHost}"`;
  while ((psRoute.length * 2) % 3 !== 0) psRoute += ' ';
  const psRouteB64 = Buffer.from(psRoute, 'utf16le').toString('base64');
  const grabProbeArg = crop916 ? `--probe --crop916 ${targetDim.w} ${targetDim.h}` : '--probe';
  const grabCapArg = crop916 ? '--crop916' : '';

  const lines = [
    '@echo off',
    'setlocal EnableExtensions DisableDelayedExpansion',
    'pushd "%~dp0" >nul 2>&1',
    'title Projecto 9x - Capturadora Roblox Privada',
    'set "__COMPAT_LAYER=HIGHDPIAWARE"',
    `set "HADES_HOST=${safeHost}"`,
    `set "HADES_PORT=${safePort}"`,
    `set "PLACE_ID=${safePlace}"`,
    'for /f "delims=" %%H in (\'powershell -NoProfile -EncodedCommand ' + psRouteB64 + '\') do set "HADES_HOST=%%H"',
    'echo ======================================================',
    'echo   Projecto 9x - Captura Exclusiva de Ventana Roblox',
    'echo   Ruta: tcp://%HADES_HOST%:%HADES_PORT%',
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
    'set "ENC_CPU=-c:v libx264 -preset superfast -tune zerolatency -pix_fmt yuv420p -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -keyint_min 60 -sc_threshold 0 -bf 0 -x264-params repeat-headers=1"',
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
    'set "ENC_ARGS=-c:v h264_nvenc -preset p4 -tune ll -rc cbr -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -bf 0"',
    'set "ENC_VF=format=nv12"',
    'set "ENC_NAME=NVIDIA-NVENC"',
    'goto enc_ready',
    ':enc_qsv',
    'set "ENC_ARGS=-c:v h264_qsv -look_ahead 0 -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -bf 0"',
    'set "ENC_VF=format=nv12"',
    'set "ENC_NAME=Intel-QSV"',
    'goto enc_ready',
    ':enc_amf',
    'set "ENC_ARGS=-c:v h264_amf -usage ultralowlatency -rc cbr -b:v 2600k -maxrate 3000k -bufsize 3000k -g 60 -bf 0"',
    'set "ENC_VF=format=nv12"',
    'set "ENC_NAME=AMD-AMF"',
    ':enc_ready',
    'del /f /q "%PROBE_TS%" >nul 2>&1',
    'echo [OK] Codificador PC: %ENC_NAME%',
    'echo [2/4] Preparando capturador exclusivo Roblox Player [v5 + Anti-AFK]...',
    'set "GRAB_DIR=%LOCALAPPDATA%\\Projecto9x"',
    'set "GRAB_EXE=%GRAB_DIR%\\p9x_grab_v5.exe"',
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
    'del /f /q "%GRAB_DIR%\\p9x_grab_v5.b64" >nul 2>&1',
    'if not exist "%GRAB_DIR%\\p9x_grab_v5.cs" (',
    '  echo [X] No se pudo generar el codigo fuente p9x_grab_v5.cs.',
    '  pause',
    '  exit /b 1',
    ')',
    '"%CSC_EXE%" /nologo /optimize+ /out:"%GRAB_EXE%" "%GRAB_DIR%\\p9x_grab_v5.cs"',
    'if errorlevel 1 (',
    '  echo [X] Error compilando capturador de ventana.',
    '  pause',
    '  exit /b 1',
    ')',
    ':have_grab',
    'echo [OK] Capturador exclusivo listo [solo Roblox Player + Anti-AFK].',
    'echo.',
    'set "RBX_PID="',
    'pushd "%GRAB_DIR%"',
    `for /f "tokens=1-4 delims=|" %%A in ('p9x_grab_v5.exe ${grabProbeArg}') do (set "RBX_PID=%%A"&set "CAP_W=%%B"&set "CAP_H=%%C"&set "WIN_TITLE=%%D")`,
    'popd',
    'if not defined RBX_PID exit /b 0',
    ':capture_loop',
    'echo [4/4] Capturando SOLO "%WIN_TITLE%" [PID %RBX_PID% - %CAP_W%x%CAP_H%] hacia %HADES_HOST%:%HADES_PORT%',
    'echo [*] Puedes pulsar "Poner Roblox en Vivo" en http://%HADES_HOST%:9090 cuando quieras.',
    'echo [*] Si cierras Roblox, la captura y el directo terminaran solos.',
    `"%GRAB_EXE%" %RBX_PID% %CAP_W% %CAP_H% ${grabCapArg} | "%FFMPEG_EXE%" -hide_banner -loglevel error -f rawvideo -pixel_format bgra -video_size %CAP_W%x%CAP_H% -framerate 30 -i pipe:0 -vf "%ENC_VF%" %ENC_ARGS% -mpegts_flags +resend_headers -muxdelay 0 -f mpegts "tcp://%HADES_HOST%:%HADES_PORT%?tcp_nodelay=1"`,
    'tasklist /FI "PID eq %RBX_PID%" 2>nul | find "%RBX_PID%" >nul',
    'if errorlevel 1 goto roblox_closed',
    'if "%ENC_NAME%"=="x264-CPU" goto capture_retry_wait',
    'echo [!] Cambiando encoder %ENC_NAME% a respaldo x264-CPU estable...',
    'set "ENC_ARGS=%ENC_CPU%"',
    'set "ENC_VF=format=yuv420p"',
    'set "ENC_NAME=x264-CPU"',
    ':capture_retry_wait',
    'echo [!] Conexion pausada mientras Roblox sigue abierto. Reintentando en 2s...',
    'ping -n 3 127.0.0.1 >nul',
    'goto capture_loop',
    ':roblox_closed',
    'echo.',
    'echo [OK] Roblox cerrado. Captura finalizada correctamente.',
    'ping -n 3 127.0.0.1 >nul',
    'exit /b 0',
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
