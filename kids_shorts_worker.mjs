import { KidsShortsBridge } from './kids_shorts_bridge.js';

const [, , operation, baseDir, zendriverDataDir] = process.argv;
const chunks = [];
for await (const chunk of process.stdin) chunks.push(chunk);
const input = JSON.parse(Buffer.concat(chunks).toString('utf8'));
const bridge = new KidsShortsBridge({ baseDir, zendriverDataDir, enableScheduler: false, cleanupOnStart: false });

const emitLog = (entry) => {
  if (!entry || !entry.message) return;
  try {
    process.stderr.write(
      JSON.stringify({
        __p9x_log: true,
        level: String(entry.level || 'info'),
        message: String(entry.message)
      }) + '\n'
    );
  } catch {}
};

bridge.on('kids_shorts_log', emitLog);

let cancelled = false;
const handleSignal = (sig) => {
  if (cancelled) return;
  cancelled = true;
  emitLog({ level: 'warn', message: `Operación Kids Shorts cancelada (${sig}).` });
  bridge.destroy();
  process.stdout.write(JSON.stringify({ ok: false, cancelled: true, error: 'Producción cancelada por el usuario.' }) + '\n');
  process.exit(130);
};
process.on('SIGTERM', () => handleSignal('SIGTERM'));
process.on('SIGINT', () => handleSignal('SIGINT'));

try {
  let result;
  switch (operation) {
    case 'produce':
      result = await new Promise((resolve, reject) => {
        bridge.on('kids_shorts_state', (state) => {
          if (state.isProducing || !state.lastResult) return;
          if (state.lastResult.status === 'error') reject(new Error(state.lastResult.error));
          else resolve(state.lastResult);
        });
        bridge.startProduction(input);
      });
      break;
    case 'upload':
      result = await bridge.uploadVideo(input.filename, input);
      if (result.status !== 'success' && result.status !== 'simulated') {
        throw new Error(result.error || 'YouTube no completó la publicación.');
      }
      break;
    case 'pending':
      result = await bridge.uploadPendingSimulated(input);
      break;
    default:
      throw new Error('Operación de Shorts desconocida.');
  }
  process.stdout.write(JSON.stringify({ ok: true, result }) + '\n');
} catch (error) {
  if (!cancelled) {
    process.stdout.write(JSON.stringify({ ok: false, error: error.message }) + '\n');
    process.exitCode = 1;
  }
} finally {
  bridge.destroy();
}
