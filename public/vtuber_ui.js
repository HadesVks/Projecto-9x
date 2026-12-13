(() => {
  const STATES = [
    { key: 'idle', label: '1. Idle (Reposo — Obligatorio)', hint: 'Mirando a cámara, respirando y parpadeando en loop' },
    { key: 'wave', label: '2. Wave (Saludo al entrar)', hint: 'Saludando con la mano cuando entra cada persona' },
    { key: 'talk', label: '3. Talk (Hablando con chat)', hint: 'Hablando y gesticulando mientras suena la voz IA' },
    { key: 'happy', label: '4. Happy (Follow / Likes)', hint: 'Sonriendo, guiñando o haciendo corazón / pulgar arriba' },
    { key: 'hype', label: '5. Hype (Regalos)', hint: 'Celebrando emocionada/o cuando llega un regalo' }
  ];

  let profiles = [];
  let selectedId = 'default';

  const $ = (id) => document.getElementById(id);

  function showStatus(msg, isError = false) {
    const el = $('vtStatusMsg');
    if (!el) return;
    el.textContent = msg || '';
    el.style.color = isError ? '#f87171' : '#38bdf8';
  }

  function getSelectedProfile() {
    return profiles.find((p) => p.id === selectedId) || profiles[0] || null;
  }

  function renderProfileSelect() {
    const sel = $('vtProfileSelect');
    if (!sel) return;
    const prev = selectedId;
    sel.innerHTML = '';
    for (const p of profiles) {
      const opt = document.createElement('option');
      opt.value = p.id;
      opt.textContent = `${p.name} (${p.readyCount}/5 clips)`;
      sel.appendChild(opt);
    }
    if (profiles.some((p) => p.id === prev)) {
      sel.value = prev;
      selectedId = prev;
    } else if (profiles[0]) {
      sel.value = profiles[0].id;
      selectedId = profiles[0].id;
    }
    fillProfileForm();
    renderClipsGrid();
  }

  function fillProfileForm() {
    const p = getSelectedProfile();
    if (!p) return;
    if ($('vtProfileName')) $('vtProfileName').value = p.name || '';
    if ($('vtProfilePersona')) $('vtProfilePersona').value = p.persona || '';
    if ($('vtProfileVoice')) $('vtProfileVoice').value = p.voice || '';
    const delBtn = $('vtDeleteProfileBtn');
    if (delBtn) delBtn.style.display = p.id === 'default' ? 'none' : '';
  }

  function renderClipsGrid() {
    const wrap = $('vtClipsGrid');
    const p = getSelectedProfile();
    if (!wrap || !p) return;
    wrap.innerHTML = '';

    for (const st of STATES) {
      const info = p.clips?.[st.key] || { ready: false, sizeKb: 0 };
      const row = document.createElement('div');
      row.className = 'war3d-gift-row';
      row.style.cssText = 'display:flex;align-items:center;justify-content:space-between;gap:8px;padding:7px 10px;flex-wrap:wrap;';

      const left = document.createElement('div');
      left.style.cssText = 'flex:1;min-width:190px;';
      left.innerHTML = `<div style="font-weight:700;font-size:13px;">${st.label}</div><div class="hint" style="margin:0;font-size:11px;">${st.hint}</div>`;

      const right = document.createElement('div');
      right.style.cssText = 'display:flex;align-items:center;gap:6px;';

      const badge = document.createElement('span');
      badge.className = info.ready ? 'tag tag-accent' : 'tag';
      badge.textContent = info.ready ? `✓ ${info.sizeKb} KB` : 'Pendiente';

      const fileInp = document.createElement('input');
      fileInp.type = 'file';
      fileInp.accept = 'video/mp4,video/quicktime,video/webm,.mp4,.mov,.webm';
      fileInp.style.display = 'none';
      fileInp.addEventListener('change', async () => {
        const file = fileInp.files?.[0];
        if (!file) return;
        fileInp.value = '';
        await uploadClip(p.id, st.key, file, upBtn);
      });

      const upBtn = document.createElement('button');
      upBtn.type = 'button';
      upBtn.className = 'btn btn-sm btn-accent-sm';
      upBtn.textContent = info.ready ? 'Reemplazar' : 'Subir MP4';
      upBtn.addEventListener('click', () => fileInp.click());

      right.appendChild(badge);
      right.appendChild(upBtn);
      right.appendChild(fileInp);

      if (info.ready) {
        const rmBtn = document.createElement('button');
        rmBtn.type = 'button';
        rmBtn.className = 'btn btn-sm btn-danger-sm';
        rmBtn.textContent = '×';
        rmBtn.title = 'Eliminar clip';
        rmBtn.addEventListener('click', async () => {
          await deleteClip(p.id, st.key);
        });
        right.appendChild(rmBtn);
      }

      row.appendChild(left);
      row.appendChild(right);
      wrap.appendChild(row);
    }
  }

  async function loadProfiles() {
    try {
      const res = await fetch('/api/vtuber/profiles', { credentials: 'same-origin' });
      if (!res.ok) return;
      const data = await res.json();
      if (data.success && Array.isArray(data.profiles)) {
        profiles = data.profiles;
        renderProfileSelect();
      }
    } catch {}
  }

  async function saveCurrentProfile() {
    const p = getSelectedProfile();
    if (!p) return;
    const payload = {
      id: p.id,
      name: $('vtProfileName')?.value.trim() || p.name,
      persona: $('vtProfilePersona')?.value.trim() || '',
      voice: $('vtProfileVoice')?.value.trim() || '',
      lang: $('dpLangSelect')?.value === 'en' ? 'en' : 'es'
    };
    showStatus('Guardando perfil VTuber...');
    try {
      const res = await fetch('/api/vtuber/profiles', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        credentials: 'same-origin',
        body: JSON.stringify(payload)
      });
      const data = await res.json();
      if (!res.ok || !data.success) throw new Error(data.error || 'Error guardando perfil.');
      profiles = data.profiles || profiles;
      selectedId = data.profile?.id || selectedId;
      renderProfileSelect();
      showStatus(`Perfil "${payload.name}" guardado.`);
    } catch (err) {
      showStatus(err.message, true);
    }
  }

  async function createNewProfile() {
    const name = window.prompt('Nombre del nuevo personaje VTuber (ej: Sofia, Alex, Luna):', '');
    if (!name || !name.trim()) return;
    showStatus('Creando perfil...');
    try {
      const res = await fetch('/api/vtuber/profiles', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        credentials: 'same-origin',
        body: JSON.stringify({ name: name.trim(), lang: $('dpLangSelect')?.value === 'en' ? 'en' : 'es' })
      });
      const data = await res.json();
      if (!res.ok || !data.success) throw new Error(data.error || 'Error creando perfil.');
      profiles = data.profiles || profiles;
      selectedId = data.profile?.id || selectedId;
      renderProfileSelect();
      showStatus(`Perfil "${name.trim()}" creado. Sube sus clips de Google Flow.`);
    } catch (err) {
      showStatus(err.message, true);
    }
  }

  async function deleteCurrentProfile() {
    const p = getSelectedProfile();
    if (!p || p.id === 'default') return;
    if (!window.confirm(`¿Eliminar el perfil VTuber "${p.name}" y todos sus clips?`)) return;
    try {
      const res = await fetch(`/api/vtuber/profiles/${encodeURIComponent(p.id)}`, {
        method: 'DELETE',
        credentials: 'same-origin'
      });
      const data = await res.json();
      if (!res.ok || !data.success) throw new Error(data.error || 'Error eliminando perfil.');
      profiles = data.profiles || [];
      selectedId = 'default';
      renderProfileSelect();
      showStatus('Perfil eliminado.');
    } catch (err) {
      showStatus(err.message, true);
    }
  }

  async function uploadClip(profileId, stateKey, file, btn) {
    const prevTxt = btn.textContent;
    btn.disabled = true;
    btn.textContent = 'Normalizando...';
    showStatus(`Subiendo y normalizando ${stateKey}.mp4 a 720x1280 @ 24fps...`);
    try {
      const res = await fetch(`/api/vtuber/profiles/${encodeURIComponent(profileId)}/clip/${encodeURIComponent(stateKey)}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/octet-stream' },
        credentials: 'same-origin',
        body: file
      });
      const data = await res.json();
      if (!res.ok || !data.success) throw new Error(data.error || 'Error subiendo clip.');
      profiles = data.profiles || profiles;
      renderProfileSelect();
      showStatus(`Clip ${stateKey}.mp4 listo para transmisión en vivo.`);
    } catch (err) {
      showStatus(err.message, true);
      btn.disabled = false;
      btn.textContent = prevTxt;
    }
  }

  async function deleteClip(profileId, stateKey) {
    try {
      const res = await fetch(`/api/vtuber/profiles/${encodeURIComponent(profileId)}/clip/${encodeURIComponent(stateKey)}`, {
        method: 'DELETE',
        credentials: 'same-origin'
      });
      const data = await res.json();
      if (!res.ok || !data.success) throw new Error(data.error || 'Error borrando clip.');
      profiles = data.profiles || profiles;
      renderProfileSelect();
      showStatus(`Clip ${stateKey}.mp4 eliminado.`);
    } catch (err) {
      showStatus(err.message, true);
    }
  }

  async function generateFlowPrompts() {
    const subject = $('vtPromptSubject')?.value.trim() || '';
    const setting = $('vtPromptSetting')?.value.trim() || '';
    const outWrap = $('vtFlowPromptsOut');
    if (!outWrap) return;
    try {
      const res = await fetch('/api/vtuber/flow-prompts', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        credentials: 'same-origin',
        body: JSON.stringify({ subject, setting })
      });
      const data = await res.json();
      if (!res.ok || !data.success || !data.prompts) throw new Error('Error generando prompts.');
      outWrap.innerHTML = '';
      outWrap.style.display = 'block';
      for (const st of STATES) {
        const txt = data.prompts[st.key] || '';
        const box = document.createElement('div');
        box.style.cssText = 'margin-top:6px;padding:8px;border-radius:10px;background:rgba(15,23,42,0.65);border:1px solid rgba(56,189,248,0.28);';
        const head = document.createElement('div');
        head.style.cssText = 'display:flex;justify-content:space-between;align-items:center;margin-bottom:4px;';
        head.innerHTML = `<strong style="font-size:12px;color:#38bdf8;">${st.label}</strong>`;
        const cpBtn = document.createElement('button');
        cpBtn.type = 'button';
        cpBtn.className = 'btn btn-sm btn-neutral-sm';
        cpBtn.textContent = 'Copiar';
        cpBtn.addEventListener('click', () => {
          navigator.clipboard?.writeText(txt).catch(() => {});
          cpBtn.textContent = '✓ Copiado';
          setTimeout(() => { cpBtn.textContent = 'Copiar'; }, 1500);
        });
        head.appendChild(cpBtn);
        const body = document.createElement('div');
        body.style.cssText = 'font-size:11px;line-height:1.35;color:#cbd5e1;word-break:break-word;';
        body.textContent = txt;
        box.appendChild(head);
        box.appendChild(body);
        outWrap.appendChild(box);
      }
    } catch (err) {
      showStatus(err.message, true);
    }
  }

  function init() {
    $('vtProfileSelect')?.addEventListener('change', (e) => {
      selectedId = e.target.value || 'default';
      fillProfileForm();
      renderClipsGrid();
    });
    $('vtNewProfileBtn')?.addEventListener('click', createNewProfile);
    $('vtSaveProfileBtn')?.addEventListener('click', saveCurrentProfile);
    $('vtDeleteProfileBtn')?.addEventListener('click', deleteCurrentProfile);
    $('vtGenPromptsBtn')?.addEventListener('click', generateFlowPrompts);
  }

  window.Projecto9xVtuber = {
    getSelectedProfileId: () => selectedId || 'default',
    reload: loadProfiles
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();
