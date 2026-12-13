(function initVoiceStudioUI() {
  const el = (id) => document.getElementById(id);
  const esc = (v) => String(v ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');

  let voicesList = [];
  let cloningReady = false;
  let selectedRefBase64 = '';
  let selectedRefFilename = '';
  let mediaRecorder = null;
  let recordedChunks = [];
  let sessionHistory = [];
  let loadedOnce = false;
  let refObjectUrl = '';

  async function apiJson(url, opts = {}) {
    const resp = await fetch(url, { credentials: 'same-origin', ...opts });
    const data = await resp.json().catch(() => ({}));
    if (!resp.ok || data.success === false) {
      throw new Error(data.error || data.message || `HTTP ${resp.status}`);
    }
    return data;
  }

  function renderVoicesUI(preferVoiceId = '') {
    const sel = el('vsVoiceSelect');
    const countTag = el('vsVoicesCountTag');
    const clonedBadge = el('vsClonedCountBadge');
    const clonedList = el('vsClonedList');

    const cloned = voicesList.filter((v) => v.cloned);
    const builtin = voicesList.filter((v) => !v.cloned);

    if (countTag) countTag.textContent = `${voicesList.length} voces`;
    if (clonedBadge) clonedBadge.textContent = String(cloned.length);

    if (sel) {
      const prev = preferVoiceId || sel.value || 'qwen3:ryan';
      let html = '';
      if (cloned.length) {
        html += `<optgroup label="Voces Clonadas (${cloned.length})">` +
          cloned.map((v) => `<option value="${esc(v.id)}">${esc(v.name || v.id)}</option>`).join('') +
          `</optgroup>`;
      }
      html += `<optgroup label="Voces Qwen3-TTS 1.7B (${builtin.length})">` +
        builtin.map((v) => `<option value="${esc(v.id)}">${esc(v.name || v.id)}</option>`).join('') +
        `</optgroup>`;
      sel.innerHTML = html;
      if (Array.from(sel.options).some((o) => o.value === prev)) {
        sel.value = prev;
      }
    }

    if (clonedList) {
      if (!cloned.length) {
        clonedList.innerHTML = '<p class="hint" style="margin:0;">Todavía no has clonado ninguna voz. Sube un audio de 3–15s arriba para crear tu primera voz.</p>';
      } else {
        clonedList.innerHTML = cloned.map((v) => {
          const slug = v.slug || String(v.id || '').replace(/^qwen3:clone:/, '');
          const meta = v.ref_duration ? `${v.ref_duration}s ref` : 'clonada';
          return `
            <div class="vs-cloned-item">
              <div class="vs-cloned-meta">
                <strong>${esc(v.display_name || v.name || slug)}</strong>
                <span class="hint" style="margin:0;">${esc(v.id)} · ${esc(meta)}</span>
              </div>
              <div class="vs-cloned-actions">
                <button type="button" class="btn btn-sm btn-accent-sm vs-use-voice-btn" data-voice-id="${esc(v.id)}">Usar</button>
                <button type="button" class="btn btn-sm btn-danger-sm vs-del-voice-btn" data-voice-slug="${esc(slug)}">Eliminar</button>
              </div>
            </div>
          `;
        }).join('');
      }
    }
  }

  function renderSessionHistory() {
    const wrap = el('vsHistoryWrap');
    const list = el('vsHistoryList');
    if (!wrap || !list) return;
    if (!sessionHistory.length) {
      wrap.style.display = 'none';
      return;
    }
    wrap.style.display = '';
    list.innerHTML = sessionHistory.slice(0, 8).map((item) => `
      <div class="vs-history-item">
        <div class="vs-history-top">
          <strong>${esc(item.voiceLabel)}</strong>
          <span class="hint" style="margin:0;">${esc(item.duration.toFixed(2))}s · ${esc(item.rate)}</span>
        </div>
        <div class="vs-history-text">"${esc(item.text.slice(0, 90))}${item.text.length > 90 ? '…' : ''}"</div>
        <div class="vs-history-controls">
          <audio controls src="${esc(item.audioUrl)}" style="height:32px;flex:1;min-width:180px;"></audio>
          <a class="btn btn-sm btn-neutral-sm" href="${esc(item.audioUrl)}" download="${esc(item.filename)}">Descargar WAV</a>
        </div>
      </div>
    `).join('');
  }

  async function loadVoices(preferVoiceId = '') {
    const engBadge = el('vsEngineBadge');
    const cloneBadge = el('vsCloneReadyBadge');
    try {
      const data = await apiJson('/api/voice-studio/voices');
      voicesList = Array.isArray(data.voices) ? data.voices : [];
      cloningReady = Boolean(data.cloningReady);
      if (engBadge) {
        engBadge.className = `tag ${data.online ? 'tag-accent' : ''}`;
        engBadge.textContent = data.online ? 'Qwen3-TTS 1.7B Online' : 'Voice Server Offline';
      }
      if (cloneBadge) {
        cloneBadge.className = `tag ${cloningReady ? 'tag-accent' : ''}`;
        cloneBadge.textContent = cloningReady ? 'Clonador Listo' : 'Descargando modelo Base...';
      }
      renderVoicesUI(preferVoiceId);
      loadedOnce = true;
    } catch (err) {
      if (engBadge) {
        engBadge.className = 'tag';
        engBadge.textContent = 'Voice Server Offline';
      }
      if (cloneBadge) {
        cloneBadge.className = 'tag';
        cloneBadge.textContent = 'Sin conexión';
      }
    }
  }

  async function handleSynthesize() {
    const btn = el('vsSynthBtn');
    const status = el('vsSynthStatus');
    const text = (el('vsTextInput')?.value || '').trim();
    const voiceSel = el('vsVoiceSelect');
    const voice = voiceSel?.value || 'qwen3:ryan';
    const voiceLabel = voiceSel?.selectedOptions?.[0]?.textContent || voice;
    const rate = el('vsRateSelect')?.value || '+0%';
    const language = el('vsLangSelect')?.value || 'Spanish';
    const instruct = el('vsInstructSelect')?.value || '';

    if (!text) {
      if (status) status.textContent = '⚠️ Escribe un texto primero.';
      el('vsTextInput')?.focus();
      return;
    }

    const t0 = Date.now();
    if (btn) btn.disabled = true;
    if (status) status.textContent = '⏳ Generando audio HD con Qwen3-TTS 1.7B en CPU (30–65s)...';

    try {
      const data = await apiJson('/api/voice-studio/synthesize', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ text, voice, rate, language, instruct })
      });
      const elapsed = ((Date.now() - t0) / 1000).toFixed(1);
      if (status) status.textContent = `✅ Listo en ${elapsed}s (${Number(data.duration || 0).toFixed(2)}s de audio)`;

      const box = el('vsPlayerBox');
      const player = el('vsAudioPlayer');
      const dl = el('vsDownloadLink');
      const title = el('vsPlayerTitle');
      const info = el('vsPlayerInfo');
      if (box) box.style.display = '';
      if (title) title.textContent = voiceLabel;
      if (info) info.textContent = `${Number(data.duration || 0).toFixed(2)}s · ${data.engine || 'Qwen3-TTS'}`;
      if (player) {
        player.src = data.audioUrl;
        player.load();
        player.play().catch(() => {});
      }
      if (dl) {
        dl.href = data.audioUrl;
        dl.download = data.filename || 'voz_qwen3.wav';
        dl.removeAttribute('aria-disabled');
        dl.removeAttribute('role');
      }

      sessionHistory.unshift({
        voice,
        voiceLabel,
        text,
        rate,
        duration: Number(data.duration || 0),
        audioUrl: data.audioUrl,
        filename: data.filename || 'voz_qwen3.wav'
      });
      renderSessionHistory();
    } catch (err) {
      if (status) status.textContent = `❌ ${err.message}`;
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  function setReferenceBlob(blob, filename) {
    const reader = new FileReader();
    reader.onload = () => {
      selectedRefBase64 = String(reader.result || '');
      selectedRefFilename = filename || 'ref.wav';
      const wrap = el('vsRefPreviewWrap');
      const info = el('vsRefFileInfo');
      const audio = el('vsRefPreviewAudio');
      if (wrap) wrap.style.display = '';
      if (info) info.textContent = `Audio listo: ${selectedRefFilename} (${(blob.size / 1024).toFixed(0)} KB)`;
      if (audio) {
        if (refObjectUrl) {
          try { URL.revokeObjectURL(refObjectUrl); } catch {}
        }
        refObjectUrl = URL.createObjectURL(blob);
        audio.src = refObjectUrl;
      }
    };
    reader.readAsDataURL(blob);
  }

  async function toggleMicRecord() {
    const btn = el('vsRecordBtn');
    const status = el('vsCloneStatus');
    if (mediaRecorder && mediaRecorder.state === 'recording') {
      mediaRecorder.stop();
      if (btn) btn.textContent = '🔴 Grabar Micrófono';
      return;
    }
    if (!navigator.mediaDevices?.getUserMedia) {
      if (status) status.textContent = '⚠️ Tu navegador bloqueó el micrófono (usa HTTPS o sube un archivo).';
      return;
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      recordedChunks = [];
      mediaRecorder = new MediaRecorder(stream);
      mediaRecorder.ondataavailable = (ev) => {
        if (ev.data && ev.data.size > 0) recordedChunks.push(ev.data);
      };
      mediaRecorder.onstop = () => {
        stream.getTracks().forEach((t) => t.stop());
        const blob = new Blob(recordedChunks, { type: mediaRecorder.mimeType || 'audio/webm' });
        setReferenceBlob(blob, 'grabacion_mic.webm');
        if (status) status.textContent = '✅ Grabación lista. Pon un nombre y pulsa Clonar.';
      };
      mediaRecorder.start();
      if (btn) btn.textContent = '⏹️ Detener Grabación';
      if (status) status.textContent = '🎙️ Grabando... habla claro durante 5 a 10 segundos y pulsa Detener.';
    } catch (err) {
      if (status) status.textContent = `❌ Micrófono no disponible: ${err.message}`;
    }
  }

  async function handleClone() {
    const btn = el('vsCloneBtn');
    const status = el('vsCloneStatus');
    const name = (el('vsCloneName')?.value || '').trim();
    if (name.length < 2) {
      if (status) status.textContent = '⚠️ Escribe un nombre para la voz (mín. 2 letras).';
      el('vsCloneName')?.focus();
      return;
    }
    if (!selectedRefBase64) {
      if (status) status.textContent = '⚠️ Sube o graba un audio de referencia primero.';
      return;
    }

    if (btn) btn.disabled = true;
    if (status) status.textContent = '🧬 Limpiando audio, transcribiendo y creando perfil 1.7B ICL Real...';

    const refText = (el('vsCloneRefText')?.value || '').trim();
    try {
      const data = await apiJson('/api/voice-studio/clone', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          name,
          refText,
          audioBase64: selectedRefBase64,
          filename: selectedRefFilename
        })
      });
      if (Array.isArray(data.voices)) {
        voicesList = data.voices;
      }
      const newVoiceId = data.voice?.id || '';
      renderVoicesUI(newVoiceId);
      const txNote = data.voice?.ref_text ? ` · ICL auto-transcrito` : '';
      if (status) status.textContent = `✅ Voz "${name}" clonada (${data.voice?.ref_duration || '?'}s${txNote}) y seleccionada.`;
      if (el('vsCloneName')) el('vsCloneName').value = '';
      if (el('vsCloneRefText')) el('vsCloneRefText').value = '';
    } catch (err) {
      if (status) status.textContent = `❌ ${err.message}`;
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  async function handleDeleteCloned(slug) {
    if (!slug) return;
    const status = el('vsCloneStatus');
    try {
      const data = await apiJson(`/api/voice-studio/voices/${encodeURIComponent(slug)}`, { method: 'DELETE' });
      if (Array.isArray(data.voices)) voicesList = data.voices;
      renderVoicesUI();
      if (status) status.textContent = `🗑️ Voz "${slug}" eliminada.`;
    } catch (err) {
      if (status) status.textContent = `❌ ${err.message}`;
    }
  }

  function wireEvents() {
    el('vsRefreshBtn')?.addEventListener('click', () => loadVoices());
    el('vsSynthBtn')?.addEventListener('click', handleSynthesize);
    el('vsCloneBtn')?.addEventListener('click', handleClone);
    el('vsRecordBtn')?.addEventListener('click', toggleMicRecord);

    el('vsTextInput')?.addEventListener('input', (e) => {
      const c = el('vsCharCount');
      if (c) c.textContent = `${e.target.value.length} / 600`;
    });

    el('vsCloneFile')?.addEventListener('change', (e) => {
      const file = e.target.files?.[0];
      if (!file) return;
      setReferenceBlob(file, file.name);
      const status = el('vsCloneStatus');
      if (status) status.textContent = '';
    });

    document.addEventListener('click', (e) => {
      const sampleBtn = e.target.closest('.vs-sample-btn');
      if (sampleBtn) {
        const inp = el('vsTextInput');
        if (inp) {
          inp.value = sampleBtn.dataset.sample || '';
          inp.dispatchEvent(new Event('input'));
          inp.focus();
        }
        return;
      }
      const useBtn = e.target.closest('.vs-use-voice-btn');
      if (useBtn) {
        const vid = useBtn.dataset.voiceId || '';
        const sel = el('vsVoiceSelect');
        if (sel && vid) {
          sel.value = vid;
          el('vsTextInput')?.focus();
        }
        return;
      }
      const delBtn = e.target.closest('.vs-del-voice-btn');
      if (delBtn) {
        handleDeleteCloned(delBtn.dataset.voiceSlug || '');
        return;
      }
      const openVoice = e.target.closest('[data-open-platform="voice"], [data-tab="voice-studio"]');
      if (openVoice && (!loadedOnce || !voicesList.length || !cloningReady)) {
        loadVoices();
      }
    });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => {
      wireEvents();
    });
  } else {
    wireEvents();
  }

  window.VoiceStudioUI = {
    reload: loadVoices,
    ensureLoaded() {
      if (!loadedOnce || !voicesList.length || !cloningReady) {
        loadVoices();
      }
    }
  };
})();
