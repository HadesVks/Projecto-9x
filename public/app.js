const state = {
  presets: {},
  qualityProfiles: {},
  donationStyles: [],
  tiktokTopics: [],
  danceStyles: [],
  accounts: [],
  monitors: [],
  streams: new Map(),
  logsByStream: new Map(),
  openLogs: new Set(),
  openLogErrorFilter: new Set(),
  openAccountEdits: new Set(),
  openMonitorEdits: new Set(),
  donationCapableStreams: new Set(),
  editingRadarHandle: null,
  sseState: 'connecting',
  alertsConfig: null,
  alertsStatus: null,
  alertSounds: [],
  danceMusic: [],
  overlayKey: '',
  editingRuleId: null,
  alertsChatFeed: [],
  onlineGifSearch: {
    items: [],
    loadedOnce: false,
    loading: false
  },
  system: null,
  vpn: null,
  vpnControlsBound: false,
  streamlabsPkce: {
    codeVerifier: ''
  },
  auth: {
    pinEnabled: false,
    authenticated: true,
    envLocked: false
  },
  bootstrapped: false,
  sse: null,
  radar: [],
  discover: {
    lastKeyword: '',
    lastMinViewers: 0,
    lastMode: 'search',
    lastLookupTarget: '',
    items: [],
    radarLoadedOnce: false,
    loading: false
  }
};

const dom = {
  vaapiPill: document.getElementById('vaapiPill'),
  ssePill: document.getElementById('ssePill'),
  activeStreamsPill: document.getElementById('activeStreamsPill'),
  vpnPill: document.getElementById('vpnPill'),
  netTrafficPill: document.getElementById('netTrafficPill'),
  quotaPill: document.getElementById('quotaPill'),
  sysResourcesPill: document.getElementById('sysResourcesPill'),
  pinBtn: document.getElementById('pinBtn'),
  vpnFeedback: document.getElementById('vpnFeedback'),
  vpnStatusBadge: document.getElementById('vpnStatusBadge'),
  vpnActiveProfile: document.getElementById('vpnActiveProfile'),
  vpnExitIp: document.getElementById('vpnExitIp'),
  vpnTunIp: document.getElementById('vpnTunIp'),
  vpnDnsList: document.getElementById('vpnDnsList'),
  vpnCredStatus: document.getElementById('vpnCredStatus'),
  vpnCredUserMasked: document.getElementById('vpnCredUserMasked'),
  btnVpnOn: document.getElementById('btnVpnOn'),
  btnVpnOff: document.getElementById('btnVpnOff'),
  btnVpnRestart: document.getElementById('btnVpnRestart'),
  btnVpnCheckIp: document.getElementById('btnVpnCheckIp'),
  btnVpnLogs: document.getElementById('btnVpnLogs'),
  vpnLogsBox: document.getElementById('vpnLogsBox'),
  ovpnFileInput: document.getElementById('ovpnFileInput'),
  ovpnActivateOnUpload: document.getElementById('ovpnActivateOnUpload'),
  btnUploadOvpn: document.getElementById('btnUploadOvpn'),
  ovpnPasteName: document.getElementById('ovpnPasteName'),
  ovpnPasteContent: document.getElementById('ovpnPasteContent'),
  ovpnPasteActivate: document.getElementById('ovpnPasteActivate'),
  btnImportOvpnPaste: document.getElementById('btnImportOvpnPaste'),
  vpnCredUser: document.getElementById('vpnCredUser'),
  vpnCredPass: document.getElementById('vpnCredPass'),
  btnSaveVpnCreds: document.getElementById('btnSaveVpnCreds'),
  btnResetTraffic: document.getElementById('btnResetTraffic'),
  netRxRate: document.getElementById('netRxRate'),
  netTxRate: document.getElementById('netTxRate'),
  netPeakRx: document.getElementById('netPeakRx'),
  netPeakTx: document.getElementById('netPeakTx'),
  netRxTotal: document.getElementById('netRxTotal'),
  netTxTotal: document.getElementById('netTxTotal'),
  netTotalBytes: document.getElementById('netTotalBytes'),
  netSessionSince: document.getElementById('netSessionSince'),
  netStreamsKbps: document.getElementById('netStreamsKbps'),
  netIfaceTotal: document.getElementById('netIfaceTotal'),
  vpnProfilesCount: document.getElementById('vpnProfilesCount'),
  vpnProfilesList: document.getElementById('vpnProfilesList'),
  radarCount: document.getElementById('radarCount'),
  monitorsCount: document.getElementById('monitorsCount'),
  accountsCount: document.getElementById('accountsCount'),
  tabBtns: document.querySelectorAll('.tab-btn'),
  tabPanels: document.querySelectorAll('.tab-panel'),

  // Stream Form
  streamForm: document.getElementById('streamForm'),
  accountSelect: document.getElementById('accountSelect'),
  streamNoAccountNotice: document.getElementById('streamNoAccountNotice'),
  streamUseVpn: document.getElementById('streamUseVpn'),
  streamRouteEffectiveHint: document.getElementById('streamRouteEffectiveHint'),
  streamLaunchErrorBanner: document.getElementById('streamLaunchErrorBanner'),
  sourceKindSwitch: document.getElementById('sourceKindSwitch'),
  sourceUrlGroup: document.getElementById('sourceUrlGroup'),
  sourceUrl: document.getElementById('sourceUrl'),
  tiktokTitleGroup: document.getElementById('tiktokTitleGroup'),
  tiktokTitle: document.getElementById('tiktokTitle'),
  tiktokTopic: document.getElementById('tiktokTopic'),
  policyWarningBox: document.getElementById('policyWarningBox'),
  modeSelect: document.getElementById('modeSelect'),
  qualitySelect: document.getElementById('qualitySelect'),
  encoderSelect: document.getElementById('encoderSelect'),
  streamAlertsGroup: document.getElementById('streamAlertsGroup'),
  streamAlertsEnabled: document.getElementById('streamAlertsEnabled'),
  streamAlertsTarget: document.getElementById('streamAlertsTarget'),
  streamAlertsGlobalHint: document.getElementById('streamAlertsGlobalHint'),
  layoutPreviewLabel: document.getElementById('layoutPreviewLabel'),
  layoutPreviewCanvas: document.getElementById('layoutPreviewCanvas'),
  layoutPreviewWarn: document.getElementById('layoutPreviewWarn'),
  lpAlertBadge: document.getElementById('lpAlertBadge'),
  lpDonBanner: document.getElementById('lpDonBanner'),
  dancePartyBox: document.getElementById('dancePartyBox'),
  streamStep1Title: document.getElementById('streamStep1Title'),
  streamStep2Title: document.getElementById('streamStep2Title'),
  streamFbLiveKeyNotice: document.getElementById('streamFbLiveKeyNotice'),
  dpModeGrid: document.getElementById('dpModeGrid'),
  dpStyleSelect: document.getElementById('dpStyleSelect'),
  dpWarGiftSection: document.getElementById('dpWarGiftSection'),
  dpWarGoalSection: document.getElementById('dpWarGoalSection'),
  dpAmbientBotsWrap: document.getElementById('dpAmbientBotsWrap'),
  dpSfxLabel: document.getElementById('dpSfxLabel'),
  dpGoalCoins: document.getElementById('dpGoalCoins'),
  dpTeamsRow: document.getElementById('dpTeamsRow'),
  dpTeamA: document.getElementById('dpTeamA'),
  dpTeamB: document.getElementById('dpTeamB'),
  dpStyleGuide: document.getElementById('dpStyleGuide'),
  dpLangSelect: document.getElementById('dpLangSelect'),
  dpHudPosGrid: document.getElementById('dpHudPosGrid'),
  dpGiftHudSelect: document.getElementById('dpGiftHudSelect'),
  dpGiftHudPos: document.getElementById('dpGiftHudPos'),
  dpGiftHudTitle: document.getElementById('dpGiftHudTitle'),
  dpGiftEditorWrap: document.getElementById('dpGiftEditorWrap'),
  dpResetGiftLabelsBtn: document.getElementById('dpResetGiftLabelsBtn'),
  dpGiftLabel_rose: document.getElementById('dpGiftLabel_rose'),
  dpGiftLabel_finger_heart: document.getElementById('dpGiftLabel_finger_heart'),
  dpGiftLabel_headphones: document.getElementById('dpGiftLabel_headphones'),
  dpGiftLabel_doughnut: document.getElementById('dpGiftLabel_doughnut'),
  dpGiftLabel_hand_hearts: document.getElementById('dpGiftLabel_hand_hearts'),
  dpMusicSelect: document.getElementById('dpMusicSelect'),
  dpMusicUploadInput: document.getElementById('dpMusicUploadInput'),
  dpUploadMusicBtn: document.getElementById('dpUploadMusicBtn'),
  dpDeleteMusicBtn: document.getElementById('dpDeleteMusicBtn'),
  dpAmbientBots: document.getElementById('dpAmbientBots'),
  dpSfxEnabled: document.getElementById('dpSfxEnabled'),
  dpNativeGiftGoal: document.getElementById('dpNativeGiftGoal'),
  dpNativeGoalBox: document.getElementById('dpNativeGoalBox'),
  dpNativeGoalDesc: document.getElementById('dpNativeGoalDesc'),
  dpSyncGoalDescBtn: document.getElementById('dpSyncGoalDescBtn'),
  dpGoalTarget_rose: document.getElementById('dpGoalTarget_rose'),
  dpGoalTarget_finger_heart: document.getElementById('dpGoalTarget_finger_heart'),
  dpGoalTarget_doughnut: document.getElementById('dpGoalTarget_doughnut'),
  dpPreview3dBtn: document.getElementById('dpPreview3dBtn'),
  dpPreview3dWrap: document.getElementById('dpPreview3dWrap'),
  dpPreview3dImg: document.getElementById('dpPreview3dImg'),
  dpPreview3dStatus: document.getElementById('dpPreview3dStatus'),
  dpPreview3dRetryBtn: document.getElementById('dpPreview3dRetryBtn'),
  streamDonationBox: document.getElementById('streamDonationBox'),
  restreamLiveGoalBox: document.getElementById('restreamLiveGoalBox'),
  rsNativeGiftGoal: document.getElementById('rsNativeGiftGoal'),
  rsNativeGoalBody: document.getElementById('rsNativeGoalBody'),
  rsNativeGoalDesc: document.getElementById('rsNativeGoalDesc'),
  rsGoalTarget_rose: document.getElementById('rsGoalTarget_rose'),
  rsGoalTarget_finger_heart: document.getElementById('rsGoalTarget_finger_heart'),
  rsGoalTarget_doughnut: document.getElementById('rsGoalTarget_doughnut'),
  donEnabled: document.getElementById('donEnabled'),
  donSettingsArea: document.getElementById('donSettingsArea'),
  donText: document.getElementById('donText'),
  donPosition: document.getElementById('donPosition'),
  donStyle: document.getElementById('donStyle'),
  donDisplayMode: document.getElementById('donDisplayMode'),
  donRotateSec: document.getElementById('donRotateSec'),
  donTimingRow: document.getElementById('donTimingRow'),
  donInterval: document.getElementById('donInterval'),
  donDuration: document.getElementById('donDuration'),
  autoReconnect: document.getElementById('autoReconnect'),
  reconnectDelay: document.getElementById('reconnectDelay'),
  streamAntiRestrictionRow: document.getElementById('streamAntiRestrictionRow'),
  antiRestrictionChk: document.getElementById('antiRestrictionChk'),
  launchStreamBtn: document.getElementById('launchStreamBtn'),
  stopAllStreamsBtn: document.getElementById('stopAllStreamsBtn'),
  streamsContainer: document.getElementById('streamsContainer'),

  // Monitor Form
  monitorForm: document.getElementById('monitorForm'),
  monName: document.getElementById('monName'),
  monChannelUrl: document.getElementById('monChannelUrl'),
  monAccountSelect: document.getElementById('monAccountSelect'),
  monNoAccountNotice: document.getElementById('monNoAccountNotice'),
  monTikTokFieldsRow: document.getElementById('monTikTokFieldsRow'),
  monTitle: document.getElementById('monTitle'),
  monTopic: document.getElementById('monTopic'),
  monMode: document.getElementById('monMode'),
  monQuality: document.getElementById('monQuality'),
  monEncoder: document.getElementById('monEncoder'),
  monUseVpn: document.getElementById('monUseVpn'),
  monIntervalSec: document.getElementById('monIntervalSec'),
  monAlertsGroup: document.getElementById('monAlertsGroup'),
  monAlertsEnabled: document.getElementById('monAlertsEnabled'),
  monAlertsTarget: document.getElementById('monAlertsTarget'),
  monAlertsGlobalHint: document.getElementById('monAlertsGlobalHint'),
  monDonEnabled: document.getElementById('monDonEnabled'),
  monDonSettingsArea: document.getElementById('monDonSettingsArea'),
  monDonText: document.getElementById('monDonText'),
  monDonPosition: document.getElementById('monDonPosition'),
  monDonStyle: document.getElementById('monDonStyle'),
  monDonDisplayMode: document.getElementById('monDonDisplayMode'),
  monDonRotateSec: document.getElementById('monDonRotateSec'),
  monDonTimingRow: document.getElementById('monDonTimingRow'),
  monDonInterval: document.getElementById('monDonInterval'),
  monDonDuration: document.getElementById('monDonDuration'),
  saveMonitorBtn: document.getElementById('saveMonitorBtn'),
  monitorsContainer: document.getElementById('monitorsContainer'),

  // Account Form
  accountForm: document.getElementById('accountForm'),
  accFormTitle: document.getElementById('accFormTitle'),
  accFormBadge: document.getElementById('accFormBadge'),
  accTikTokGuide: document.getElementById('accTikTokGuide'),
  accPlatformHelpBox: document.getElementById('accPlatformHelpBox'),
  fbOfficialWizardCard: document.getElementById('fbOfficialWizardCard'),
  accName: document.getElementById('accName'),
  accPlatformGroup: document.getElementById('accPlatformGroup'),
  accPlatform: document.getElementById('accPlatform'),
  accAuthTypeGroup: document.getElementById('accAuthTypeGroup'),
  accAuthType: document.getElementById('accAuthType'),
  accCookiesArea: document.getElementById('accCookiesArea'),
  accCookiesFile: document.getElementById('accCookiesFile'),
  accCookiesJson: document.getElementById('accCookiesJson'),
  accCookiesDetectBox: document.getElementById('accCookiesDetectBox'),
  accStreamlabsArea: document.getElementById('accStreamlabsArea'),
  slAuthStartBtn: document.getElementById('slAuthStartBtn'),
  accStreamlabsStatus: document.getElementById('accStreamlabsStatus'),
  slRedirectBox: document.getElementById('slRedirectBox'),
  slCallbackUrl: document.getElementById('slCallbackUrl'),
  slExchangeBtn: document.getElementById('slExchangeBtn'),
  accStreamlabsToken: document.getElementById('accStreamlabsToken'),
  accStreamlabsCategory: document.getElementById('accStreamlabsCategory'),
  accManualArea: document.getElementById('accManualArea'),
  accTikTokUsernameGroup: document.getElementById('accTikTokUsernameGroup'),
  accUsername: document.getElementById('accUsername'),
  accRtmpServer: document.getElementById('accRtmpServer'),
  accStreamKey: document.getElementById('accStreamKey'),
  accFacebookArea: document.getElementById('accFacebookArea'),
  accFbPageId: document.getElementById('accFbPageId'),
  accFbAccessToken: document.getElementById('accFbAccessToken'),
  accYouTubeArea: document.getElementById('accYouTubeArea'),
  accYtChannelKey: document.getElementById('accYtChannelKey'),
  accUseVpn: document.getElementById('accUseVpn'),
  saveAccountBtn: document.getElementById('saveAccountBtn'),
  accountsListTitle: document.getElementById('accountsListTitle'),
  accountsListHint: document.getElementById('accountsListHint'),
  accountsVerifyAllBtn: document.getElementById('accountsVerifyAllBtn'),
  accountsCookieHealthBanner: document.getElementById('accountsCookieHealthBanner'),
  accountsContainer: document.getElementById('accountsContainer'),
  accountsBackupCard: document.getElementById('accountsBackupCard'),

  // PIN Modals
  pinLockModal: document.getElementById('pinLockModal'),
  pinUnlockInput: document.getElementById('pinUnlockInput'),
  pinUnlockError: document.getElementById('pinUnlockError'),
  pinUnlockBtn: document.getElementById('pinUnlockBtn'),
  pinConfigModal: document.getElementById('pinConfigModal'),
  pinConfigInput: document.getElementById('pinConfigInput'),
  pinConfigError: document.getElementById('pinConfigError'),
  pinSaveBtn: document.getElementById('pinSaveBtn'),
  pinDisableBtn: document.getElementById('pinDisableBtn'),
  pinLogoutBtn: document.getElementById('pinLogoutBtn'),
  pinCloseModalBtn: document.getElementById('pinCloseModalBtn'),

  // Discover & Radar
  discoverKeyword: document.getElementById('discoverKeyword'),
  discoverMinViewers: document.getElementById('discoverMinViewers'),
  discoverTargetAccountSelect: document.getElementById('discoverTargetAccountSelect'),
  discoverSearchBtn: document.getElementById('discoverSearchBtn'),
  discoverLookupBtn: document.getElementById('discoverLookupBtn'),
  discoverRefreshBtn: document.getElementById('discoverRefreshBtn'),
  discoverPresets: document.getElementById('discoverPresets'),
  discoverStatusBanner: document.getElementById('discoverStatusBanner'),
  radarHandleInput: document.getElementById('radarHandleInput'),
  radarNoteInput: document.getElementById('radarNoteInput'),
  radarAddBtn: document.getElementById('radarAddBtn'),
  radarCheckBtn: document.getElementById('radarCheckBtn'),
  radarList: document.getElementById('radarList'),
  discoverResultsTitle: document.getElementById('discoverResultsTitle'),
  discoverCacheHint: document.getElementById('discoverCacheHint'),
  discoverResultsGrid: document.getElementById('discoverResultsGrid'),

  // Alerts GIF Tab
  alertsGifsCount: document.getElementById('alertsGifsCount'),
  alertsEnabledTag: document.getElementById('alertsEnabledTag'),
  alEnabled: document.getElementById('alEnabled'),
  alBurnIn: document.getElementById('alBurnIn'),
  alShowText: document.getElementById('alShowText'),
  alSoundEnabled: document.getElementById('alSoundEnabled'),
  alFallbackPool: document.getElementById('alFallbackPool'),
  alPoolMode: document.getElementById('alPoolMode'),
  alPosition: document.getElementById('alPosition'),
  alSizePx: document.getElementById('alSizePx'),
  alDurationSec: document.getElementById('alDurationSec'),
  alCooldownSec: document.getElementById('alCooldownSec'),
  alPerUserCooldownSec: document.getElementById('alPerUserCooldownSec'),
  alMaxQueueSize: document.getElementById('alMaxQueueSize'),
  alEulerKey: document.getElementById('alEulerKey'),
  alClearEulerKeyBtn: document.getElementById('alClearEulerKeyBtn'),
  alSoundFile: document.getElementById('alSoundFile'),
  alUploadSoundBtn: document.getElementById('alUploadSoundBtn'),
  alSoundSelect: document.getElementById('alSoundSelect'),
  alTestSoundBtn: document.getElementById('alTestSoundBtn'),
  alDeleteSoundBtn: document.getElementById('alDeleteSoundBtn'),
  alResetSoundBtn: document.getElementById('alResetSoundBtn'),
  alCurrentSoundHint: document.getElementById('alCurrentSoundHint'),
  alSaveConfigBtn: document.getElementById('alSaveConfigBtn'),
  alClearQueueBtn: document.getElementById('alClearQueueBtn'),
  alTestAllBtn: document.getElementById('alTestAllBtn'),
  alManualUserInput: document.getElementById('alManualUserInput'),
  alConnectManualBtn: document.getElementById('alConnectManualBtn'),
  alDisconnectManualBtn: document.getElementById('alDisconnectManualBtn'),
  alListenersList: document.getElementById('alListenersList'),
  alActiveStatusBanner: document.getElementById('alActiveStatusBanner'),
  alTestUser: document.getElementById('alTestUser'),
  alTestMsg: document.getElementById('alTestMsg'),
  alTestTarget: document.getElementById('alTestTarget'),
  alTestGifId: document.getElementById('alTestGifId'),
  alRunCustomTestBtn: document.getElementById('alRunCustomTestBtn'),
  alRecentChatFeed: document.getElementById('alRecentChatFeed'),
  alCopyOverlayUrlBtn: document.getElementById('alCopyOverlayUrlBtn'),
  alOpenOverlayLink: document.getElementById('alOpenOverlayLink'),
  alOverlayStreamSelect: document.getElementById('alOverlayStreamSelect'),
  alOverlayMuteChk: document.getElementById('alOverlayMuteChk'),
  alOverlayUrlInput: document.getElementById('alOverlayUrlInput'),
  alOverlayIframe: document.getElementById('alOverlayIframe'),
  alOnlineSearchInput: document.getElementById('alOnlineSearchInput'),
  alOnlineSourceSelect: document.getElementById('alOnlineSourceSelect'),
  alOnlineSearchBtn: document.getElementById('alOnlineSearchBtn'),
  alOnlinePresets: document.getElementById('alOnlinePresets'),
  alDirectGifUrlInput: document.getElementById('alDirectGifUrlInput'),
  alImportUrlBtn: document.getElementById('alImportUrlBtn'),
  alOnlineResultsHint: document.getElementById('alOnlineResultsHint'),
  alOnlineResultsGrid: document.getElementById('alOnlineResultsGrid'),
  alGifNameInput: document.getElementById('alGifNameInput'),
  alGifFileInput: document.getElementById('alGifFileInput'),
  alUploadGifBtn: document.getElementById('alUploadGifBtn'),
  alGifsGrid: document.getElementById('alGifsGrid'),
  alRuleName: document.getElementById('alRuleName'),
  alRuleMatchType: document.getElementById('alRuleMatchType'),
  alRulePattern: document.getElementById('alRulePattern'),
  alRuleGifSelect: document.getElementById('alRuleGifSelect'),
  alRuleTemplate: document.getElementById('alRuleTemplate'),
  alRuleDuration: document.getElementById('alRuleDuration'),
  alRulePoolMode: document.getElementById('alRulePoolMode'),
  alRulePriority: document.getElementById('alRulePriority'),
  alRuleCooldown: document.getElementById('alRuleCooldown'),
  alRuleCancelBtn: document.getElementById('alRuleCancelBtn'),
  alRuleSaveBtn: document.getElementById('alRuleSaveBtn'),
  alRulesList: document.getElementById('alRulesList')
};

function esc(value) {
  return String(value ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function uiIcon(id, cls = 'ico') {
  return `<svg class="${cls}" aria-hidden="true"><use href="#ico-${id}"/></svg>`;
}

function getActivePlatformFilter() {
  const p = window.Projecto9xHub?.getActivePlatform?.();
  return ['tiktok', 'youtube', 'facebook'].includes(p) ? p : null;
}

function getPlatformDisplayName(p) {
  if (p === 'tiktok') return 'TikTok';
  if (p === 'youtube') return 'YouTube Live';
  if (p === 'facebook') return 'Facebook';
  return 'esta plataforma';
}

function isProjectedKidsShortsAccount(acc) {
  return Boolean(acc && (acc.source === 'kids_shorts_oauth' || acc.readOnly === true));
}

function getStreamableAccounts() {
  return state.accounts.filter((a) => !isProjectedKidsShortsAccount(a));
}

function getFilteredAccountsForActivePlatform() {
  const plat = getActivePlatformFilter();
  if (!plat) return state.accounts;
  return state.accounts.filter((a) => a.platform === plat);
}

async function refreshAccountsFromServer() {
  try {
    const res = await apiJson('/api/accounts');
    if (Array.isArray(res?.accounts)) {
      state.accounts = res.accounts;
      renderAccounts();
      renderAccountSelect();
      window.Projecto9xHub?.refresh?.();
    }
  } catch {}
}

function openKidsShortsChannels() {
  if (window.Projecto9xHub?.openPlatform) {
    window.Projecto9xHub.openPlatform('youtube', 'kids-shorts');
  } else {
    switchTab('kids-shorts');
  }
  window.Projecto9xKidsShorts?.openSubView?.('channels');
}

async function startProjectedYouTubeOAuth(channelId, btn) {
  if (!channelId) return;
  if (btn) btn.disabled = true;
  try {
    const ksSnap = window.Projecto9xKidsShorts?.getState?.();
    const clientType = ksSnap?.googleApp?.clientType || 'installed';
    const port = window.location.port ? `:${window.location.port}` : '';
    const redirectUri = clientType === 'web'
      ? `${window.location.origin}/oauth/youtube/callback`
      : `http://127.0.0.1${port}/oauth/youtube/callback`;
    const res = await apiJson(`/api/kids-shorts/oauth/${encodeURIComponent(channelId)}/start`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ redirectUri })
    });
    if (res?.authUrl) {
      window.open(res.authUrl, '_blank');
    }
    notify('Se abrió Google para autorizar el canal YouTube. Al finalizar se actualizarán tus cuentas automáticamente.');
  } catch (err) {
    notify(err.message || 'No se pudo iniciar OAuth de YouTube. Revisa la App de Google en Kids Shorts.', true);
  } finally {
    if (btn) btn.disabled = false;
  }
}

function formatUptime(totalSec) {
  const sec = Math.max(0, Math.floor(Number(totalSec) || 0));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  const pad = (n) => String(n).padStart(2, '0');
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

function formatRelativeTime(iso) {
  if (iso === null || iso === undefined || iso === '') return 'Nunca';
  const num = Number(iso);
  const ts = Number.isFinite(num)
    ? (num < 1e12 ? num * 1000 : num)
    : new Date(iso).getTime();
  if (!Number.isFinite(ts)) return String(iso);
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return `hace ${diffSec}s`;
  if (diffSec < 3600) return `hace ${Math.floor(diffSec / 60)}m`;
  return `hace ${Math.floor(diffSec / 3600)}h`;
}

function notify(message, isError = false) {
  const bar = document.getElementById(isError ? 'errorNotice' : 'statusNotice');
  bar.textContent = message;
  bar.classList.add('is-visible');
  window.Projecto9xMotion?.animateStatusFeedback?.(bar);
  clearTimeout(bar.dismissTimer);
  bar.dismissTimer = setTimeout(() => bar.classList.remove('is-visible'), isError ? 8500 : 4500);
}

function isRustPanel() {
  return document.documentElement.dataset.backend === 'rust';
}

function parseUseVpnValue(raw) {
  if (raw === true || raw === 'true') return true;
  if (raw === false || raw === 'false') return false;
  return null;
}

function formatUseVpnValue(val) {
  if (val === true) return 'true';
  if (val === false) return 'false';
  return '';
}

function resolveRouteFromAccount(overrideUseVpn, account) {
  if (overrideUseVpn === true) return { route: 'p9x-vpn', source: 'override directo' };
  if (overrideUseVpn === false) return { route: 'direct', source: 'override directo' };
  const accVpn = account?.useVpn ?? account?.use_vpn;
  if (accVpn === true) return { route: 'p9x-vpn', source: 'heredada de cuenta' };
  if (accVpn === false) return { route: 'direct', source: 'heredada de cuenta' };
  if (account?.platform === 'tiktok') return { route: 'p9x-vpn', source: 'default TikTok' };
  return { route: 'direct', source: 'default plataforma' };
}

function formatRoutePillHtml(effectiveRoute, requestedRoute, listenPort = null) {
  const eff = effectiveRoute === 'p9x-vpn' ? 'p9x-vpn' : 'direct';
  const req = requestedRoute === 'p9x-vpn' || requestedRoute === 'direct' ? requestedRoute : eff;
  const cls = eff === 'p9x-vpn' ? 'route-pill route-pill-vpn' : 'route-pill route-pill-direct';
  const portTxt = eff === 'p9x-vpn' && listenPort ? ` :${esc(listenPort)}` : '';
  const label = eff === 'p9x-vpn' ? `VPN (p9x-vpn${portTxt})` : 'Directo (sin VPN)';
  const reqTitle = `Ruta solicitada: ${req} · Ruta efectiva: ${eff}`;
  const reqNote = req !== eff ? ` <span class="hint">(solicitada: ${esc(req)})</span>` : '';
  return `<span class="${cls}" data-route-effective="${esc(eff)}" data-route-requested="${esc(req)}" title="${esc(reqTitle)}">${label}</span>${reqNote}`;
}

function renderStreamLaunchError(err) {
  const box = dom.streamLaunchErrorBanner;
  if (!box) return;
  if (!err) {
    box.style.display = 'none';
    box.innerHTML = '';
    return;
  }
  const isVpnDown = Boolean(err.vpnDown || (err.status === 503 && /vpn|tun-p9x/i.test(String(err.message || ''))));
  const title = isVpnDown
    ? 'La VPN de TikTok (p9x-vpn) no está activa — emisión bloqueada sin fuga a tu IP'
    : 'No se pudo iniciar la transmisión';
  const techDetail = isVpnDown
    ? 'HTTP 503 · VPN (p9x-vpn) caída'
    : `Detalle técnico${err.status ? ` (HTTP ${err.status})` : ''}`;
  box.innerHTML = `
    <strong>${esc(title)}</strong>
    <div>${esc(err.message || 'No se pudo iniciar la transmisión.')}</div>
    <details class="tech-details-inline" style="margin-top:6px;">
      <summary>Ver detalles</summary>
      <div class="hint" style="margin-top:4px;">${esc(techDetail)}</div>
    </details>
    ${isVpnDown ? `
      <div class="live-error-banner-actions">
        <button type="button" class="btn btn-sm btn-accent-sm" data-err-act="open-vpn">Abrir VPN (Solo TikTok)</button>
        <button type="button" class="btn btn-sm btn-neutral-sm" data-err-act="force-direct">Usar Sin VPN (directo)</button>
      </div>
    ` : ''}
  `;
  box.style.display = 'block';
}

function updateStreamRouteHint() {
  if (!dom.streamRouteEffectiveHint) return;
  const acc = state.accounts.find((a) => a.id === dom.accountSelect?.value);
  const overrideVal = parseUseVpnValue(dom.streamUseVpn?.value);
  const info = resolveRouteFromAccount(overrideVal, acc);
  const label = info.route === 'p9x-vpn'
    ? 'Con VPN (p9x-vpn — bloquea con 503 si el túnel cae)'
    : 'Sin VPN (directo por red del host)';
  dom.streamRouteEffectiveHint.textContent = `Ruta efectiva: ${label} · ${info.source}`;
}

async function apiJson(url, options = {}) {
  const res = await fetch(url, {
    credentials: 'same-origin',
    ...options
  });
  const data = await res.json().catch(() => null);
  if (res.status === 401) {
    state.auth.pinEnabled = true;
    state.auth.authenticated = false;
    closeSSE();
    openPinLockModal('Sesión expirada o bloqueada. Ingresa tu PIN.');
    const err = new Error(data?.error || 'Autenticación requerida');
    err.status = 401;
    err.data = data;
    throw err;
  }
  if (res.status === 501) {
    const err = new Error(data?.error || 'El servidor aún no admite esta operación.');
    err.status = 501;
    err.data = data;
    throw err;
  }
  if (!res.ok || !data || data.ok === false || data.success === false) {
    const isVpnDown = Boolean(data?.vpnDown || (res.status === 503 && /vpn|tun-p9x/i.test(String(data?.error || ''))));
    const dependencyErrors = {
      422: 'Datos de formulario inválidos o incompletos (HTTP 422).',
      424: 'Falta una dependencia para completar esta acción.',
      502: 'El servicio externo no confirmó la operación.',
      503: isVpnDown
        ? 'VPN (p9x-vpn) caída o desconectada: transmisión bloqueada sin fallback a IP local.'
        : 'El servicio no está disponible en este momento.'
    };
    const fallback = res.ok ? 'El servidor no devolvió una respuesta válida.'
      : (dependencyErrors[res.status] || (res.status === 404 || res.status === 405
        ? 'Esta acción no está disponible.' : `Error HTTP ${res.status}`));
    const err = new Error(data?.error || fallback);
    err.status = res.status;
    err.vpnDown = isVpnDown;
    err.data = data;
    throw err;
  }
  return data;
}

// --- Tabs ---
const VIRTUAL_TAB_MAP = {
  war3d: { panel: 'streams' },
  'growth-autopilot': { panel: 'growth' },
  'growth-series': { panel: 'growth' },
  'growth-clips': { panel: 'growth' },
  'alerts-core': { panel: 'alerts' },
  'alerts-rules': { panel: 'alerts' },
  'alerts-tts': { panel: 'alerts' },
};

function switchTab(target, opts = {}) {
  const normalizedTarget = target === 'growth' ? 'growth-autopilot'
    : (target === 'alerts' ? 'alerts-core' : target);
  const vMap = VIRTUAL_TAB_MAP[normalizedTarget] || null;
  const isWar3d = normalizedTarget === 'war3d';
  const panelTarget = vMap ? vMap.panel : normalizedTarget;
  dom.tabBtns.forEach((button) => {
    const active = button.dataset.tab === normalizedTarget;
    button.classList.toggle('active', active);
    if (active) button.setAttribute('aria-current', 'page');
    else button.removeAttribute('aria-current');
  });
  dom.tabPanels.forEach((p) => p.classList.toggle('active', p.id === `tab-${panelTarget}`));
  const streamsPanel = document.getElementById('tab-streams');
  if (streamsPanel) streamsPanel.classList.toggle('is-war3d-studio', isWar3d);
  if (dom.streamStep1Title) {
    dom.streamStep1Title.textContent = isWar3d ? '2. Cuenta y Destino' : '1. Cuenta y Origen';
  }
  if (dom.streamStep2Title) {
    dom.streamStep2Title.textContent = isWar3d ? '1. Escena Interactiva y Calidad' : '2. Encuadre y Calidad';
  }
  if (isWar3d && dom.modeSelect) {
    dom.modeSelect.value = 'dance_party';
    updateLayoutPreview();
    if (state.bootstrapped && dom.dpPreview3dImg && dom.dpPreview3dImg.hidden) {
      handleLoadWarPreview3D();
    }
  } else if (panelTarget === 'streams' && dom.modeSelect && dom.modeSelect.value === 'dance_party') {
    dom.modeSelect.value = 'vertical_blur';
    updateLayoutPreview();
  }
  if (!opts.fromHub) {
    try {
      window.scrollTo({ top: 0, left: 0, behavior: 'auto' });
      const mainEl = document.querySelector('.studio-main');
      if (mainEl && typeof mainEl.scrollTop === 'number') mainEl.scrollTop = 0;
    } catch {}
  }
  if (panelTarget === 'discover' && state.bootstrapped && !state.discover.radarLoadedOnce && state.radar.length > 0) {
    loadRadarStatus(false);
  }
  if (normalizedTarget === 'alerts-rules' && state.bootstrapped && !state.onlineGifSearch.loadedOnce) {
    handleSearchOnlineGifs('');
  }
  if (panelTarget === 'warmup' && state.bootstrapped) {
    window.Projecto9xWarmup?.ensureLoaded?.();
  }
  if (!opts.fromHub && window.Projecto9xHub) {
    window.Projecto9xHub.syncTabFromOutside(normalizedTarget);
  }
}

function initTabs() {
  dom.activeStreamsPill?.addEventListener('click', () => {
    if (!state.bootstrapped) return;
    window.Projecto9xHub?.openPlatform('system', 'streams');
    dom.streamsContainer.scrollIntoView({ block: 'start' });
    dom.streamsContainer.focus({ preventScroll: true });
  });
  dom.tabBtns.forEach((btn) => {
    btn.addEventListener('click', () => {
      switchTab(btn.dataset.tab);
      document.querySelector('.tab-panel.active')?.focus({ preventScroll: true });
    });
  });
}

// --- PIN / Auth Modals ---
function setInlineError(el, msg = '') {
  if (!el) return;
  el.textContent = msg;
  el.style.display = msg ? 'block' : 'none';
}

function updateSsePill(mode) {
  state.sseState = mode;
  if (!dom.ssePill) return;
  dom.ssePill.className = 'sys-pill';
  if (mode === 'open') {
    dom.ssePill.textContent = '● SSE: Conectado';
    dom.ssePill.classList.add('pill-ok');
  } else if (mode === 'reconnecting') {
    dom.ssePill.textContent = '◐ SSE: Reconectando';
    dom.ssePill.classList.add('pill-warn');
  } else {
    dom.ssePill.textContent = '✕ SSE: Sin señal';
    dom.ssePill.classList.add('pill-danger');
  }
}

function updatePinButtonUI() {
  if (!dom.pinBtn) return;
  const enabled = state.auth.pinEnabled;
  dom.pinBtn.innerHTML = `${uiIcon('lock')} <span>${enabled ? 'PIN Activo' : 'PIN'}</span>`;
  dom.pinBtn.classList.toggle('pill-ok', enabled);
  dom.pinBtn.title = state.auth.envLocked
    ? 'PIN bloqueado por variable de entorno ADMIN_PIN'
    : 'Configurar o bloquear panel con PIN';
}

const pinReturnFocus = new WeakMap();

function activePinModal() {
  return [dom.pinLockModal, dom.pinConfigModal].find((modal) => modal?.classList.contains('open'));
}

function pinModalControls(modal) {
  return [...modal.querySelectorAll('input, button, a[href], [tabindex]')].filter((control) =>
    !control.disabled && control.tabIndex >= 0 && control.getClientRects().length > 0
  );
}

function focusPinModal(modal) {
  const input = modal === dom.pinLockModal ? dom.pinUnlockInput : dom.pinConfigInput;
  const preferred = input && !input.disabled ? input : dom.pinCloseModalBtn;
  (preferred || modal).focus({ preventScroll: true });
}

function showPinModal(modal, trigger = document.activeElement) {
  pinReturnFocus.set(modal, trigger);
  modal.classList.add('open');
  document.body.classList.add('pin-modal-open');
  window.Projecto9xMotion?.animateModalOpen?.(modal.querySelector('.pin-modal-card'));
  focusPinModal(modal);
}

function hidePinModal(modal) {
  if (!modal?.classList.contains('open')) return;
  window.Projecto9xMotion?.cancelChannel?.('modal');
  modal.classList.remove('open');
  const remaining = activePinModal();
  document.body.classList.toggle('pin-modal-open', Boolean(remaining));
  const trigger = pinReturnFocus.get(modal);
  pinReturnFocus.delete(modal);
  if (remaining) focusPinModal(remaining);
  else if (trigger?.isConnected && trigger.getClientRects().length && trigger !== document.body) {
    trigger.focus({ preventScroll: true });
  } else {
    dom.pinBtn?.focus({ preventScroll: true });
  }
}

function openPinLockModal(msg = '') {
  if (!dom.pinLockModal) return;
  setInlineError(dom.pinUnlockError, msg);
  if (dom.pinLockModal.classList.contains('open')) return;
  closePinConfigModal();
  const sessionBadge = document.getElementById('cmdSessionBadge');
  if (sessionBadge) {
    sessionBadge.textContent = 'Bloqueado por PIN';
    sessionBadge.className = 'hub-status-pill is-warn';
  }
  if (dom.pinUnlockInput) {
    dom.pinUnlockInput.type = 'password';
    dom.pinUnlockInput.value = '';
  }
  showPinModal(dom.pinLockModal);
}

function closePinLockModal() {
  if (!dom.pinLockModal) return;
  hidePinModal(dom.pinLockModal);
  setInlineError(dom.pinUnlockError, '');
  if (dom.pinUnlockInput) {
    dom.pinUnlockInput.type = 'password';
    dom.pinUnlockInput.value = '';
  }
}

function openPinConfigModal() {
  if (!dom.pinConfigModal || activePinModal()) return;
  dom.pinConfigInput.type = 'password';
  dom.pinConfigInput.value = '';
  setInlineError(dom.pinConfigError, '');
  dom.pinConfigInput.disabled = state.auth.envLocked;
  dom.pinSaveBtn.disabled = state.auth.envLocked;
  dom.pinDisableBtn.disabled = state.auth.envLocked || !state.auth.pinEnabled;
  dom.pinDisableBtn.style.display = state.auth.pinEnabled ? 'inline-flex' : 'none';
  dom.pinLogoutBtn.style.display = state.auth.pinEnabled ? 'inline-flex' : 'none';
  if (state.auth.envLocked) {
    dom.pinConfigInput.placeholder = 'Gestionado por variable ADMIN_PIN';
  } else {
    dom.pinConfigInput.placeholder = 'Nuevo PIN (mínimo 4 caracteres)';
  }
  showPinModal(dom.pinConfigModal, dom.pinBtn);
}

function closePinConfigModal() {
  if (!dom.pinConfigModal) return;
  hidePinModal(dom.pinConfigModal);
  setInlineError(dom.pinConfigError, '');
  dom.pinConfigInput.type = 'password';
  dom.pinConfigInput.value = '';
}

async function fetchAuthStatus() {
  const res = await fetch('/api/auth/status', { credentials: 'same-origin' });
  const data = await res.json();
  state.auth = {
    pinEnabled: Boolean(data.pinEnabled),
    authenticated: Boolean(data.authenticated),
    envLocked: Boolean(data.envLocked)
  };
  updatePinButtonUI();
  return state.auth;
}

async function handlePinUnlock() {
  if (dom.pinUnlockBtn.disabled) return;
  const pin = dom.pinUnlockInput.value.trim();
  if (!pin) {
    setInlineError(dom.pinUnlockError, 'Ingresa tu PIN.');
    return;
  }
  dom.pinUnlockBtn.disabled = true;
  setInlineError(dom.pinUnlockError, '');
  try {
    const res = await fetch('/api/auth/login', {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pin })
    });
    const data = await res.json();
    if (!res.ok || !data.success) {
      throw new Error(data.error || 'PIN incorrecto');
    }
    closePinLockModal();
    await fetchAuthStatus();
    await loadBootstrap();
    connectSSE();
    notify('Panel desbloqueado.');
  } catch (err) {
    setInlineError(dom.pinUnlockError, err.message);
  } finally {
    dom.pinUnlockBtn.disabled = false;
  }
}

async function handlePinSave() {
  if (dom.pinSaveBtn.disabled) return;
  const pin = dom.pinConfigInput.value.trim();
  if (pin.length < 4) {
    setInlineError(dom.pinConfigError, 'El PIN debe tener al menos 4 caracteres.');
    notify('El PIN debe tener al menos 4 caracteres.', true);
    return;
  }
  setInlineError(dom.pinConfigError, '');
  dom.pinSaveBtn.disabled = true;
  try {
    await apiJson('/api/auth/pin', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pin })
    });
    await fetchAuthStatus();
    closePinConfigModal();
    notify('PIN de seguridad guardado y activado.');
  } catch (err) {
    setInlineError(dom.pinConfigError, err.message);
    notify(err.message, true);
  } finally {
    dom.pinSaveBtn.disabled = false;
  }
}

async function handlePinDisable() {
  if (!confirm('¿Desactivar la protección por PIN del panel?')) return;
  setInlineError(dom.pinConfigError, '');
  dom.pinDisableBtn.disabled = true;
  try {
    await apiJson('/api/auth/pin', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pin: '' })
    });
    await fetchAuthStatus();
    closePinConfigModal();
    notify('Protección PIN desactivada.');
  } catch (err) {
    setInlineError(dom.pinConfigError, err.message);
    notify(err.message, true);
  } finally {
    dom.pinDisableBtn.disabled = false;
  }
}

async function handlePinLogout() {
  try {
    await fetch('/api/auth/logout', { method: 'POST', credentials: 'same-origin' });
  } catch {}
  closePinConfigModal();
  closeSSE();
  state.auth.authenticated = false;
  openPinLockModal('');
}

// --- System Pills ---
function renderSystemMetrics(sys) {
  if (!sys) return;
  state.system = sys;

  if (sys.vaapiSupported) {
    dom.vaapiPill.textContent = 'GPU: Intel VAAPI';
    dom.vaapiPill.classList.add('pill-ok');
  } else {
    dom.vaapiPill.textContent = sys.vaapiSupported === false ? 'Codificación: CPU' : 'Codificación: automática';
    dom.vaapiPill.classList.remove('pill-ok');
  }

  const active = Number.isFinite(sys.activeStreams)
    ? sys.activeStreams
    : Array.from(state.streams.values()).filter((s) => ['running', 'starting', 'checking', 'reconnecting'].includes(s.status)).length;

  dom.activeStreamsPill.textContent = active ? `Directos · ${active} en vivo` : 'Directos';
  dom.activeStreamsPill.classList.toggle('pill-live', active > 0);

  if (dom.quotaPill) {
    const q = sys.rapidApiQuota;
    dom.quotaPill.classList.remove('pill-ok', 'pill-warn', 'pill-danger');
    if (q && Number.isFinite(Number(q.remaining)) && Number.isFinite(Number(q.limit))) {
      const rem = Number(q.remaining);
      const lim = Number(q.limit);
      dom.quotaPill.textContent = q.ecoMode ? `API: ${rem}/${lim} ECO` : `API: ${rem}/${lim}`;
      if (rem < 500) dom.quotaPill.classList.add('pill-danger');
      else if (rem < 1500 || q.ecoMode) dom.quotaPill.classList.add('pill-warn');
      else dom.quotaPill.classList.add('pill-ok');
      const resetSecLeft = q.resetEpoch ? Math.max(0, Math.round(q.resetEpoch - Date.now() / 1000)) : 0;
      const resetHint = resetSecLeft > 0
        ? ` • Reset en ~${resetSecLeft >= 3600 ? `${Math.round(resetSecLeft / 3600)}h` : `${Math.max(1, Math.round(resetSecLeft / 60))}m`}`
        : '';
      const ecoHint = q.ecoMode ? ' • Modo ECO activo (latido ≥30s)' : '';
      dom.quotaPill.title = q.updated
        ? `RapidAPI EulerStream • Usados: ${q.used ?? '--'} (${q.pctLeft ?? '--'}% libre)${ecoHint}${resetHint} • Act: ${formatRelativeTime(q.updated)}`
        : 'Cuota RapidAPI';
    } else {
      dom.quotaPill.textContent = 'API: --/--';
      dom.quotaPill.title = 'Sin lecturas recientes de cuota RapidAPI (0 llamadas extra)';
    }
  }

  const tempStr = sys.tempC !== null && sys.tempC !== undefined ? ` • ${sys.tempC}°C` : '';
  const cpu = sys.cpuApproxPct ?? sys.cpuPct ?? '--';
  const mem = sys.ramUsedGb ?? (Number.isFinite(sys.memUsedMb) ? (sys.memUsedMb / 1024).toFixed(1) : '--');
  const total = sys.ramTotalGb ?? (Number.isFinite(sys.memTotalMb) ? (sys.memTotalMb / 1024).toFixed(1) : '--');
  dom.sysResourcesPill.textContent = `CPU ${cpu}% • RAM ${mem}/${total} GB${tempStr}`;

  if (sys.network) {
    renderNetworkMetrics(sys.network);
  }
  if (sys.vpn) {
    renderVpnSummaryPill(sys.vpn);
  }
}

function formatBytes(bytes) {
  const n = Number(bytes) || 0;
  if (n < 1024) return `${Math.round(n)} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let val = n / 1024;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val >= 100 ? val.toFixed(0) : val >= 10 ? val.toFixed(1) : val.toFixed(2)} ${units[idx]}`;
}

function formatRate(bytesPerSec) {
  return `${formatBytes(bytesPerSec)}/s`;
}

function formatBitrateDisplay(raw) {
  if (raw === null || raw === undefined || raw === '') return '0 kbps';
  const s = String(raw).trim();
  if (/kbits\/s/i.test(s)) return s.replace(/kbits\/s/i, ' kbps');
  if (/bits\/s|bps/i.test(s)) return s;
  return `${s} kbps`;
}

function setVpnFeedback(msg, isError = false) {
  if (!dom.vpnFeedback) return;
  if (!msg) {
    dom.vpnFeedback.style.display = 'none';
    dom.vpnFeedback.textContent = '';
    return;
  }
  dom.vpnFeedback.style.display = 'block';
  dom.vpnFeedback.className = `vpn-feedback ${isError ? 'err' : 'ok'}`;
  dom.vpnFeedback.textContent = msg;
}

function renderVpnSummaryPill(vpn) {
  if (!dom.vpnPill || !vpn) return;
  dom.vpnPill.className = 'sys-pill sys-pill-btn';
  if (vpn.tunUp) {
    const loc = vpn.exitIp?.ip ? `${vpn.exitIp.country || 'VPN'} ${vpn.exitIp.ip}` : (vpn.activeProfileName || 'ON');
    dom.vpnPill.innerHTML = `${uiIcon('shield')} <span>VPN TikTok: ${esc(loc)}</span>`;
    dom.vpnPill.classList.add('pill-ok');
  } else if (vpn.serviceActive || vpn.serviceState === 'activating') {
    dom.vpnPill.innerHTML = `${uiIcon('shield')} <span>VPN TikTok: Conectando</span>`;
    dom.vpnPill.classList.add('pill-warn');
  } else {
    dom.vpnPill.innerHTML = `${uiIcon('shield')} <span>VPN TikTok: OFF</span>`;
    dom.vpnPill.classList.add('pill-danger');
  }
}

function renderNetworkMetrics(net) {
  if (!net) return;
  if (dom.netTrafficPill) {
    dom.netTrafficPill.textContent = `Tunel ↓${formatRate(net.rxBps)} ↑${formatRate(net.txBps)} (${formatBytes(net.totalBytes)})`;
  }
  if (dom.netRxRate) dom.netRxRate.textContent = formatRate(net.rxBps);
  if (dom.netTxRate) dom.netTxRate.textContent = formatRate(net.txBps);
  if (dom.netPeakRx) dom.netPeakRx.textContent = `Pico: ${formatRate(net.peakRxBps)}`;
  if (dom.netPeakTx) dom.netPeakTx.textContent = `Pico: ${formatRate(net.peakTxBps)}`;
  if (dom.netRxTotal) dom.netRxTotal.textContent = formatBytes(net.rxBytes);
  if (dom.netTxTotal) dom.netTxTotal.textContent = formatBytes(net.txBytes);
  if (dom.netTotalBytes) dom.netTotalBytes.textContent = formatBytes(net.totalBytes);
  if (dom.netStreamsKbps) dom.netStreamsKbps.textContent = `${Math.round(net.activeStreamsKbps || 0)} kbps`;
  if (dom.netIfaceTotal) dom.netIfaceTotal.textContent = `Interfaz tun-p9x: ${formatBytes(net.ifaceTotalBytes)}`;
  if (dom.netSessionSince && net.sessionStartedAt) {
    try {
      const t = new Date(net.sessionStartedAt).toLocaleTimeString();
      dom.netSessionSince.textContent = `Desde ${t}`;
    } catch {}
  }
}

function renderVpnState(vpnState) {
  if (!vpnState) return;
  state.vpn = vpnState;
  const canFailover = vpnState.canFailover ?? (Array.isArray(vpnState.profiles)
    ? vpnState.profiles.some((profile) => profile.id === vpnState.activeProfileId)
      && vpnState.profiles.some((profile) => profile.id && profile.id !== vpnState.activeProfileId)
    : undefined);
  for (const btn of [dom.btnVpnRestart, document.getElementById('vpnWdRotateNowBtn')]) {
    if (!btn || canFailover === undefined) continue;
    btn.disabled = !canFailover;
    const hintId = `${btn.id}FailoverHint`;
    let hint = document.getElementById(hintId);
    if (!hint) {
      hint = document.createElement('span');
      hint.id = hintId;
      hint.className = 'hint';
      btn.after(hint);
    }
    hint.hidden = canFailover;
    hint.textContent = canFailover ? '' : vpnState.profiles?.length === 1
      ? 'Solo hay un perfil VPN configurado. Agrega un segundo .ovpn para habilitar failover.'
      : 'Failover requiere un perfil VPN activo y un perfil alternativo.';
    if (canFailover) btn.removeAttribute('aria-describedby');
    else btn.setAttribute('aria-describedby', hintId);
  }

  const activeProfile = Array.isArray(vpnState.profiles)
    ? vpnState.profiles.find((p) => p.id === vpnState.activeProfileId) || null
    : null;

  renderVpnSummaryPill({
    ...vpnState,
    activeProfileName: activeProfile ? (activeProfile.serverLabel || activeProfile.name) : '',
  });

  if (vpnState.network) {
    renderNetworkMetrics(vpnState.network);
  }

  if (dom.vpnStatusBadge) {
    dom.vpnStatusBadge.className = 'vpn-badge';
    if (vpnState.tunUp) {
      dom.vpnStatusBadge.classList.add('vpn-badge-ok');
      dom.vpnStatusBadge.textContent = 'Conectado';
    } else if (vpnState.serviceActive || vpnState.serviceState === 'activating') {
      dom.vpnStatusBadge.classList.add('vpn-badge-warn');
      dom.vpnStatusBadge.textContent = 'Conectando...';
    } else {
      dom.vpnStatusBadge.classList.add('vpn-badge-off');
      dom.vpnStatusBadge.textContent = 'Apagado (Kill Switch)';
    }
  }

  if (dom.vpnActiveProfile) {
    dom.vpnActiveProfile.textContent = activeProfile
      ? `${activeProfile.name}${activeProfile.serverLabel ? ` (${activeProfile.serverLabel})` : ''}`
      : (vpnState.activeProfileId || 'Ninguno');
  }

  if (dom.vpnExitIp) {
    if (!vpnState.tunUp) {
      dom.vpnExitIp.textContent = 'Sin salida (túnel apagado — sin fuga real)';
    } else if (vpnState.exitIp?.ip) {
      const locParts = [vpnState.exitIp.city, vpnState.exitIp.country].filter(Boolean).join(', ');
      dom.vpnExitIp.textContent = `${vpnState.exitIp.ip}${locParts ? ` • ${locParts}` : ''}`;
    } else if (vpnState.exitIp?.error) {
      dom.vpnExitIp.textContent = vpnState.exitIp.error;
    } else {
      dom.vpnExitIp.textContent = 'Consultando...';
    }
  }

  if (dom.vpnTunIp) {
    dom.vpnTunIp.textContent = vpnState.tunUp ? `tun-p9x • ${vpnState.tunIp}` : 'Inactiva';
  }
  if (dom.vpnDnsList) {
    dom.vpnDnsList.textContent = Array.isArray(vpnState.dnsServers) && vpnState.dnsServers.length > 0
      ? vpnState.dnsServers.join(', ')
      : '--';
  }
  if (dom.vpnCredStatus) {
    dom.vpnCredStatus.textContent = vpnState.hasCredentials
      ? `Configuradas (${vpnState.usernameMasked || 'ok'})`
      : 'Pendientes de configurar';
  }
  if (dom.vpnCredUserMasked) {
    dom.vpnCredUserMasked.textContent = vpnState.usernameMasked || 'sin usuario';
  }

  if (dom.btnVpnOn) dom.btnVpnOn.disabled = Boolean(vpnState.tunUp || vpnState.serviceActive);
  if (dom.btnVpnOff) dom.btnVpnOff.disabled = !vpnState.tunUp && !vpnState.serviceActive;

  const profiles = Array.isArray(vpnState.profiles) ? vpnState.profiles : [];
  if (dom.vpnProfilesCount) dom.vpnProfilesCount.textContent = String(profiles.length);

  if (dom.vpnProfilesList) {
    if (profiles.length === 0) {
      dom.vpnProfilesList.innerHTML = '<div class="vpn-empty">No hay archivos .ovpn guardados aún.</div>';
    } else {
      dom.vpnProfilesList.innerHTML = profiles.map((p) => {
        const remotesText = Array.isArray(p.remotes) && p.remotes.length > 0
          ? p.remotes.slice(0, 2).join(', ') + (p.remotes.length > 2 ? ` (+${p.remotes.length - 2})` : '')
          : 'Sin remotos';
        const kb = ((Number(p.sizeBytes) || 0) / 1024).toFixed(1);
        return `
          <div class="vpn-profile-item ${p.active ? 'active' : ''}">
            <div class="vpn-profile-meta">
              <div class="vpn-profile-title">
                <span>${esc(p.name)}</span>
                ${p.active ? '<span class="vpn-badge vpn-badge-ok">ACTIVO</span>' : ''}
              </div>
              <div class="vpn-profile-sub">
                ${p.serverLabel ? `${esc(p.serverLabel)} • ` : ''}${esc((p.proto || 'udp').toUpperCase())} • ${esc(remotesText)} • ${kb} KB${p.exitSuffix ? ` • sufijo ${esc(p.exitSuffix)}` : ''}
              </div>
            </div>
            <div class="vpn-actions">
              <button type="button" class="btn btn-sm ${p.active ? '' : 'btn-primary'}" data-vpn-activate="${esc(p.id)}" ${p.active ? 'disabled' : ''}>Usar</button>
              <button type="button" class="btn btn-sm btn-danger" data-vpn-delete="${esc(p.id)}" ${p.active ? 'disabled title="No puedes eliminar el perfil activo"' : 'title="Eliminar perfil"'} aria-label="Eliminar perfil VPN">${uiIcon('trash')}</button>
            </div>
          </div>
        `;
      }).join('');
    }
  }
}

async function vpnApi(url, options = {}) {
  const headers = options.body
    ? { 'Content-Type': 'application/json', ...(options.headers || {}) }
    : options.headers;
  return apiJson(url, { ...options, headers });
}

async function fetchVpnStatus(checkIp = false) {
  try {
    const data = await vpnApi(`/api/vpn/status${checkIp ? '?checkIp=1' : ''}`);
    renderVpnState(data);
    return data;
  } catch (err) {
    setVpnFeedback(err.message, true);
    return null;
  }
}

function setVpnButtonsBusy(busy) {
  [
    dom.btnVpnOn,
    dom.btnVpnOff,
    dom.btnVpnRestart,
    dom.btnVpnCheckIp,
    dom.btnVpnLogs,
    dom.btnUploadOvpn,
    dom.btnImportOvpnPaste,
    dom.btnSaveVpnCreds,
    dom.btnResetTraffic,
  ].forEach((btn) => {
    if (btn) btn.disabled = busy;
  });
  if (dom.vpnProfilesList) {
    dom.vpnProfilesList.querySelectorAll('button').forEach((btn) => {
      if (busy) btn.disabled = true;
    });
  }
}

function initVpnControls() {
  if (state.vpnControlsBound) return;
  state.vpnControlsBound = true;

  dom.vpnPill?.addEventListener('click', () => {
    const plat = window.Projecto9xHub?.getActivePlatform?.();
    if (window.Projecto9xHub?.openPlatform) {
      window.Projecto9xHub.openPlatform(plat === 'tiktok' ? 'tiktok' : 'system', 'vpn');
    } else {
      document.querySelector('.tab-btn[data-tab="vpn"]')?.click();
    }
  });

  document.querySelector('.tab-btn[data-tab="vpn"]')?.addEventListener('click', () => {
    fetchVpnStatus(false);
  });

  async function runVpnToggle(action, label) {
    if (action === 'restart' && dom.btnVpnRestart?.disabled) return;
    if (action === 'off') {
      const activeCount = Array.from(state.streams.values()).filter((s) => s.status === 'running' || s.status === 'starting' || s.status === 'checking').length;
      if (activeCount > 0 && !confirm(`Hay ${activeCount} transmisión(es) activa(s). Si apagas la VPN el Kill Switch cortará la salida a internet. ¿Apagar VPN?`)) {
        return;
      }
    }
    setVpnFeedback(`${label}...`);
    setVpnButtonsBusy(true);
    try {
      const endpoint = isRustPanel() && action === 'restart' ? '/api/vpn/failover' : '/api/vpn/toggle';
      const payload = isRustPanel() ? { enable: action !== 'off' } : { action };
      const data = await vpnApi(endpoint, { method: 'POST', body: JSON.stringify(payload) });
      renderVpnState(data);
      setVpnFeedback(action === 'off' ? 'VPN apagada (Kill Switch activo).' : 'VPN conectada correctamente.');
    } catch (err) {
      setVpnFeedback(err.message, true);
    } finally {
      setVpnButtonsBusy(false);
      if (state.vpn) renderVpnState(state.vpn);
    }
  }

  dom.btnVpnOn?.addEventListener('click', () => runVpnToggle('on', 'Encendiendo ProtonVPN'));
  dom.btnVpnOff?.addEventListener('click', () => runVpnToggle('off', 'Apagando ProtonVPN'));
  dom.btnVpnRestart?.addEventListener('click', () => runVpnToggle('restart', 'Reconectando túnel ProtonVPN'));

  dom.btnVpnCheckIp?.addEventListener('click', async () => {
    setVpnFeedback('Verificando IP pública dentro del namespace VPN...');
    setVpnButtonsBusy(true);
    try {
      const data = await fetchVpnStatus(true);
      if (data) {
        setVpnFeedback(
          data.tunUp && data.exitIp?.ip
            ? `Salida verificada: ${data.exitIp.ip} (${data.exitIp.country || 'VPN'})`
            : 'Túnel VPN apagado (sin salida a internet).'
        );
      }
    } finally {
      setVpnButtonsBusy(false);
      if (state.vpn) renderVpnState(state.vpn);
    }
  });

  dom.btnVpnLogs?.addEventListener('click', async () => {
    if (!dom.vpnLogsBox) return;
    if (dom.vpnLogsBox.style.display === 'block') {
      dom.vpnLogsBox.style.display = 'none';
      return;
    }
    dom.btnVpnLogs.disabled = true;
    dom.vpnLogsBox.textContent = 'Cargando últimos registros de OpenVPN (journalctl)...';
    dom.vpnLogsBox.style.display = 'block';
    try {
      const data = await vpnApi('/api/vpn/logs');
      const lines = Array.isArray(data.lines) ? data.lines : [];
      dom.vpnLogsBox.textContent = lines.length > 0
        ? lines.join('\n')
        : 'Sin registros recientes en journald para p9x-openvpn.service.';
      dom.vpnLogsBox.scrollTop = dom.vpnLogsBox.scrollHeight;
    } catch (err) {
      dom.vpnLogsBox.textContent = `Error leyendo logs: ${err.message}`;
    } finally {
      dom.btnVpnLogs.disabled = false;
    }
  });

  dom.ovpnPasteActivate?.addEventListener('change', () => {
    if (dom.btnImportOvpnPaste) {
      dom.btnImportOvpnPaste.textContent = dom.ovpnPasteActivate.checked
        ? 'Guardar y Activar'
        : 'Guardar Perfil';
    }
  });

  dom.btnUploadOvpn?.addEventListener('click', async () => {
    const fileList = dom.ovpnFileInput?.files;
    if (!fileList || fileList.length === 0) {
      setVpnFeedback('Selecciona uno o más archivos .ovpn primero.', true);
      return;
    }
    setVpnButtonsBusy(true);
    setVpnFeedback(`Subiendo ${fileList.length} archivo(s) .ovpn...`);
    try {
      const files = await Promise.all(
        Array.from(fileList).map(async (f) => ({
          name: f.name,
          content: await f.text(),
        }))
      );
      const activateLast = Boolean(dom.ovpnActivateOnUpload?.checked);
      const data = await vpnApi('/api/vpn/profiles', {
        method: 'POST',
        body: JSON.stringify({ files, activateLast }),
      });
      renderVpnState(data);
      if (dom.ovpnFileInput) dom.ovpnFileInput.value = '';
      setVpnFeedback(`Se importaron ${files.length} perfil(es) .ovpn correctamente.`);
    } catch (err) {
      setVpnFeedback(err.message, true);
    } finally {
      setVpnButtonsBusy(false);
      if (state.vpn) renderVpnState(state.vpn);
    }
  });

  dom.btnImportOvpnPaste?.addEventListener('click', async () => {
    const name = (dom.ovpnPasteName?.value || '').trim() || 'manual-perfil.ovpn';
    const content = (dom.ovpnPasteContent?.value || '').trim();
    if (!content) {
      setVpnFeedback('Pega el contenido del archivo .ovpn.', true);
      return;
    }
    const activate = dom.ovpnPasteActivate ? Boolean(dom.ovpnPasteActivate.checked) : true;
    setVpnButtonsBusy(true);
    setVpnFeedback(activate ? 'Importando perfil .ovpn y activando...' : 'Guardando perfil .ovpn...');
    try {
      const data = await vpnApi('/api/vpn/profiles', {
        method: 'POST',
        body: JSON.stringify({ name, content, activate }),
      });
      renderVpnState(data);
      if (dom.ovpnPasteName) dom.ovpnPasteName.value = '';
      if (dom.ovpnPasteContent) dom.ovpnPasteContent.value = '';
      setVpnFeedback(activate ? 'Perfil .ovpn importado y activado.' : 'Perfil .ovpn guardado sin activar.');
    } catch (err) {
      setVpnFeedback(err.message, true);
    } finally {
      setVpnButtonsBusy(false);
      if (state.vpn) renderVpnState(state.vpn);
    }
  });

  dom.btnSaveVpnCreds?.addEventListener('click', async () => {
    const username = (dom.vpnCredUser?.value || '').trim();
    const password = (dom.vpnCredPass?.value || '').trim();
    if (!username || !password) {
      setVpnFeedback('Ingresa usuario y contraseña OpenVPN.', true);
      return;
    }
    setVpnButtonsBusy(true);
    setVpnFeedback('Guardando credenciales OpenVPN y reconectando...');
    try {
      const data = await vpnApi('/api/vpn/credentials', {
        method: 'POST',
        body: JSON.stringify({ username, password }),
      });
      renderVpnState(data);
      if (dom.vpnCredUser) dom.vpnCredUser.value = '';
      if (dom.vpnCredPass) dom.vpnCredPass.value = '';
      setVpnFeedback('Credenciales OpenVPN actualizadas.');
    } catch (err) {
      setVpnFeedback(err.message, true);
    } finally {
      setVpnButtonsBusy(false);
      if (state.vpn) renderVpnState(state.vpn);
    }
  });

  dom.btnResetTraffic?.addEventListener('click', async () => {
    try {
      const data = await vpnApi('/api/vpn/reset-traffic', { method: 'POST', body: '{}' });
      if (data.network) renderNetworkMetrics(data.network);
      setVpnFeedback('Contadores de consumo de red reiniciados.');
    } catch (err) {
      setVpnFeedback(err.message, true);
    }
  });

  dom.vpnProfilesList?.addEventListener('click', async (ev) => {
    const activateBtn = ev.target.closest('[data-vpn-activate]');
    const deleteBtn = ev.target.closest('[data-vpn-delete]');

    if (activateBtn) {
      const id = activateBtn.getAttribute('data-vpn-activate');
      setVpnButtonsBusy(true);
      setVpnFeedback(`Cambiando a perfil ${id} y reconectando...`);
      try {
        const data = await vpnApi(`/api/vpn/profiles/${encodeURIComponent(id)}/activate`, {
          method: 'POST',
          body: '{}',
        });
        renderVpnState(data);
        setVpnFeedback(`Perfil ${id} activado correctamente.`);
      } catch (err) {
        setVpnFeedback(err.message, true);
      } finally {
        setVpnButtonsBusy(false);
        if (state.vpn) renderVpnState(state.vpn);
      }
      return;
    }

    if (deleteBtn) {
      const id = deleteBtn.getAttribute('data-vpn-delete');
      if (!confirm(`¿Eliminar el perfil .ovpn "${id}"?`)) return;
      try {
        const data = await vpnApi(`/api/vpn/profiles/${encodeURIComponent(id)}`, {
          method: 'DELETE',
        });
        renderVpnState(data);
        setVpnFeedback(`Perfil ${id} eliminado.`);
      } catch (err) {
        setVpnFeedback(err.message, true);
      }
    }
  });
}

// --- Dynamic Selects ---
function populateSelectOptions() {
  const topics = Array.isArray(state.tiktokTopics) ? state.tiktokTopics : [];
  for (const sel of [dom.tiktokTopic, dom.monTopic]) {
    if (!sel) continue;
    const prev = sel.value;
    sel.innerHTML = '';
    for (const t of topics) {
      const opt = document.createElement('option');
      opt.value = String(t.id ?? t.value ?? '');
      opt.textContent = t.name || t.label || t.title || String(t.id);
      sel.appendChild(opt);
    }
    if (prev && Array.from(sel.options).some((o) => o.value === prev)) {
      sel.value = prev;
    } else if (sel.options.length > 0 && !sel.value) {
      const hasGaming = Array.from(sel.options).some((o) => o.value === '5');
      if (hasGaming) sel.value = '5';
    }
  }

  const stylesRaw = state.donationStyles;
  const styleEntries = Array.isArray(stylesRaw)
    ? stylesRaw.map((s) => [s.id ?? s.value, s.label || s.name || s.id])
    : Object.entries(stylesRaw || {}).map(([k, v]) => [k, v?.label || v?.name || k]);

  if (styleEntries.length > 0) {
    for (const sel of [dom.donStyle, dom.monDonStyle]) {
      if (!sel) continue;
      const prev = sel.value;
      sel.innerHTML = '';
      for (const [id, label] of styleEntries) {
        const opt = document.createElement('option');
        opt.value = String(id);
        opt.textContent = String(label);
        sel.appendChild(opt);
      }
      if (prev && Array.from(sel.options).some((o) => o.value === prev)) {
        sel.value = prev;
      }
    }
  }

  const profiles = state.qualityProfiles || {};
  const profileEntries = Object.entries(profiles);
  if (profileEntries.length > 0) {
    for (const sel of [dom.qualitySelect, dom.monQuality]) {
      if (!sel) continue;
      const prev = sel.value;
      sel.innerHTML = '';
      for (const [id, p] of profileEntries) {
        const opt = document.createElement('option');
        opt.value = id;
        opt.textContent = p?.label || `${id} (${p?.videoBitrate || ''})`;
        sel.appendChild(opt);
      }
      if (prev && Array.from(sel.options).some((o) => o.value === prev)) {
        sel.value = prev;
      }
    }
  }

  if (Array.isArray(state.danceStyles) && state.danceStyles.length > 0) {
    const styleOptionsHtml = state.danceStyles.map((st) =>
      `<option value="${esc(st.id)}">${esc(st.label)}</option>`
    ).join('');
    for (const sel of [dom.dpStyleSelect, document.getElementById('schedDanceStyle')].filter(Boolean)) {
      const prev = sel.value || 'faction_war';
      sel.innerHTML = styleOptionsHtml;
      if (state.danceStyles.some((st) => st.id === prev)) {
        sel.value = prev;
      }
    }
  }
}

// --- Accounts UI ---
function syncAccountFormFields() {
  const plat = dom.accPlatform.value;
  const isTikTok = plat === 'tiktok';
  const activePlat = getActivePlatformFilter();
  dom.accAuthTypeGroup.style.display = isTikTok ? 'block' : 'none';

  const mode = isTikTok ? dom.accAuthType.value : 'manual';
  const useCookies = isTikTok && mode === 'cookies';
  const useStreamlabs = isTikTok && mode === 'streamlabs';
  const useManual = !isTikTok || mode === 'manual';

  dom.accCookiesArea.style.display = useCookies ? 'block' : 'none';
  if (dom.accStreamlabsArea) {
    dom.accStreamlabsArea.style.display = useStreamlabs ? 'block' : 'none';
  }
  dom.accManualArea.style.display = useManual ? 'block' : 'none';
  if (dom.accTikTokUsernameGroup) {
    dom.accTikTokUsernameGroup.style.display = isTikTok ? 'block' : 'none';
  }
  if (dom.accFacebookArea) {
    dom.accFacebookArea.style.display = plat === 'facebook' ? 'block' : 'none';
  }
  if (dom.accYouTubeArea) {
    dom.accYouTubeArea.style.display = plat === 'youtube' ? 'block' : 'none';
  }
  if (dom.accTikTokGuide) {
    dom.accTikTokGuide.style.display = (!activePlat && isTikTok) || activePlat === 'tiktok' ? '' : 'none';
  }

  if (useManual) {
    const presetUrls = new Set(
      Object.values(state.presets || {}).map((p) => (p?.rtmpServer || '').trim()).filter(Boolean)
    );
    const curVal = (dom.accRtmpServer.value || '').trim();
    if (!curVal || presetUrls.has(curVal)) {
      dom.accRtmpServer.value = state.presets[plat]?.rtmpServer || '';
    }
  }
}

function applyAccountFormPlatformScope(platformId) {
  const plat = ['tiktok', 'youtube', 'facebook'].includes(platformId) ? platformId : null;
  if (dom.accPlatform) {
    Array.from(dom.accPlatform.options).forEach((opt) => {
      const keep = !plat || opt.value === plat;
      opt.hidden = !keep;
      opt.disabled = !keep;
    });
    if (plat) {
      dom.accPlatform.value = plat;
    }
  }
  if (dom.accPlatformGroup) {
    dom.accPlatformGroup.style.display = plat ? 'none' : '';
  }
  if (dom.fbOfficialWizardCard) {
    dom.fbOfficialWizardCard.style.display = plat === 'facebook' ? '' : 'none';
  }
  const safetyCard = document.getElementById('safetyDetectorCard');
  if (safetyCard) {
    safetyCard.style.display = (plat === 'youtube' || plat === 'facebook') ? 'none' : '';
  }

  if (plat === 'tiktok') {
    if (dom.accFormTitle) dom.accFormTitle.textContent = 'Agregar Cuenta de TikTok';
    if (dom.accFormBadge) dom.accFormBadge.textContent = 'TikTok';
    if (dom.accName) dom.accName.placeholder = 'Ej: TikTok Principal, Cuenta 0→1K...';
    if (dom.accPlatformHelpBox) {
      dom.accPlatformHelpBox.style.display = 'none';
      dom.accPlatformHelpBox.innerHTML = '';
    }
    if (dom.accountsListTitle) dom.accountsListTitle.textContent = 'Cuentas de TikTok';
    if (dom.accountsListHint) dom.accountsListHint.textContent = 'Verifica permisos LIVE, salud de cookies o renueva sesiones';
    if (dom.accountsVerifyAllBtn) dom.accountsVerifyAllBtn.style.display = '';
    if (dom.accountsBackupCard) dom.accountsBackupCard.style.display = 'none';
  } else if (plat === 'youtube') {
    if (dom.accFormTitle) dom.accFormTitle.textContent = 'Agregar Cuenta de YouTube Live';
    if (dom.accFormBadge) dom.accFormBadge.textContent = 'YouTube RTMP';
    if (dom.accName) dom.accName.placeholder = 'Ej: Mi Canal YouTube Gaming...';
    if (dom.accPlatformHelpBox) {
      dom.accPlatformHelpBox.style.display = '';
      dom.accPlatformHelpBox.innerHTML = `
        <div><strong>Para directos YouTube Live / Roblox Live:</strong> pega aquí tu <strong>Stream Key RTMP</strong> de YouTube Studio.</div>
        <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;margin-top:4px;">
          <small>Los canales automáticos de <strong>YouTube Shorts</strong> usan OAuth2 dentro de la pestaña Canales de YouTube.</small>
          <button type="button" class="btn btn-sm btn-accent-sm" data-open-platform="youtube" data-open-tab="kids-shorts" data-ks-subview="channels">Conectar canal para Shorts</button>
        </div>`;
    }
    if (dom.accountsListTitle) dom.accountsListTitle.textContent = 'Cuentas de YouTube Live (RTMP)';
    if (dom.accountsListHint) dom.accountsListHint.textContent = 'Claves RTMP para YouTube Live 24/7 y Roblox Dance Live';
    if (dom.accountsVerifyAllBtn) dom.accountsVerifyAllBtn.style.display = 'none';
    if (dom.accountsCookieHealthBanner) dom.accountsCookieHealthBanner.style.display = 'none';
    if (dom.accountsBackupCard) dom.accountsBackupCard.style.display = 'none';
  } else if (plat === 'facebook') {
    if (dom.accFormTitle) dom.accFormTitle.textContent = 'Configurar Live (Facebook RTMPS)';
    if (dom.accFormBadge) dom.accFormBadge.textContent = 'Facebook Live';
    if (dom.accName) dom.accName.placeholder = 'Ej: Mi Página de Facebook...';
    if (dom.accPlatformHelpBox) {
      dom.accPlatformHelpBox.style.display = '';
      dom.accPlatformHelpBox.innerHTML = `
        <div><strong>Flujos separados:</strong> usa la tarjeta superior <strong>Conectar para Reels</strong> para Graph API y publicación de Reels, o este formulario <strong>Configurar Live</strong> para tu servidor RTMPS y clave de transmisión.</div>`;
    }
    if (dom.accountsListTitle) dom.accountsListTitle.textContent = 'Páginas de Facebook';
    if (dom.accountsListHint) dom.accountsListHint.textContent = 'Verifica seguidores de tu Página o edita Token y Stream Key';
    if (dom.accountsVerifyAllBtn) dom.accountsVerifyAllBtn.style.display = 'none';
    if (dom.accountsCookieHealthBanner) dom.accountsCookieHealthBanner.style.display = 'none';
    if (dom.accountsBackupCard) dom.accountsBackupCard.style.display = 'none';
  } else {
    if (dom.accFormTitle) dom.accFormTitle.textContent = 'Agregar Cuenta';
    if (dom.accFormBadge) dom.accFormBadge.textContent = 'Todas las plataformas';
    if (dom.accName) dom.accName.placeholder = 'Ej: TikTok Principal, YouTube Live, Página FB...';
    if (dom.accPlatformHelpBox) {
      dom.accPlatformHelpBox.style.display = 'none';
      dom.accPlatformHelpBox.innerHTML = '';
    }
    if (dom.accountsListTitle) dom.accountsListTitle.textContent = 'Todas mis Cuentas';
    if (dom.accountsListHint) dom.accountsListHint.textContent = 'Vista global de TikTok, YouTube, Facebook y otras plataformas';
    if (dom.accountsVerifyAllBtn) dom.accountsVerifyAllBtn.style.display = '';
    if (dom.accountsBackupCard) dom.accountsBackupCard.style.display = '';
  }

  syncAccountFormFields();
}

async function startStreamlabsOAuthFlow(btn, redirectBox, statusEl) {
  if (btn) {
    btn.disabled = true;
    btn.textContent = 'Generando enlace...';
  }
  try {
    const data = await apiJson('/api/accounts/streamlabs/auth-start', { method: 'POST' });
    state.streamlabsPkce.codeVerifier = data.codeVerifier;
    if (redirectBox) redirectBox.style.display = 'block';
    if (statusEl) statusEl.textContent = 'Autoriza TikTok en Streamlabs y pega la URL de retorno.';
    window.open(data.authUrl, '_blank', 'noopener');
    notify('Se abrió Streamlabs. Tras iniciar sesión con TikTok, copia la URL 127.0.0.1:?code=... y pégala abajo.');
  } catch (err) {
    notify(err.message, true);
  } finally {
    if (btn) {
      btn.disabled = false;
      btn.textContent = 'Abrir Login Streamlabs';
    }
  }
}

async function exchangeStreamlabsOAuthCode({ codeInput, tokenInput, redirectBox, statusEl, btn }) {
  const rawCode = String(codeInput?.value || '').trim();
  const verifier = state.streamlabsPkce.codeVerifier;
  if (!rawCode) {
    notify('Pega la URL de redirección (o el código ?code=...) primero.', true);
    return;
  }
  if (!verifier) {
    notify('Primero pulsa "Abrir Login Streamlabs" para generar un enlace válido.', true);
    return;
  }
  if (btn) {
    btn.disabled = true;
    btn.textContent = 'Canjeando...';
  }
  try {
    const data = await apiJson('/api/accounts/streamlabs/auth-exchange', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ codeOrUrl: rawCode, codeVerifier: verifier })
    });
    if (tokenInput) tokenInput.value = data.oauthToken;
    if (codeInput) codeInput.value = '';
    if (redirectBox) redirectBox.style.display = 'none';
    if (statusEl) statusEl.textContent = 'Token Streamlabs obtenido y listo para guardar.';
    notify('Token Streamlabs obtenido correctamente.');
  } catch (err) {
    notify(err.message, true);
  } finally {
    if (btn) {
      btn.disabled = false;
      btn.textContent = 'Canjear Código';
    }
  }
}

async function handleSearchStreamlabsCategories(id, btn) {
  const card = btn.closest('.account-card');
  const queryInp = card?.querySelector('.acc-edit-sl-cat-query');
  const selectEl = card?.querySelector('.acc-edit-sl-cat-select');
  if (!selectEl) return;
  const q = String(queryInp?.value || '').trim();
  btn.disabled = true;
  btn.textContent = 'Buscando...';
  try {
    const data = await apiJson(`/api/accounts/${encodeURIComponent(id)}/streamlabs/categories?q=${encodeURIComponent(q)}`);
    const cats = Array.isArray(data.categories) ? data.categories : [];
    const current = selectEl.value;
    selectEl.innerHTML = '';
    for (const c of cats) {
      const opt = document.createElement('option');
      opt.value = c.game_mask_id || '';
      opt.textContent = c.game_mask_id ? `${c.full_name} (${c.game_mask_id})` : `${c.full_name || 'Other'}`;
      opt.dataset.label = c.full_name || 'Other';
      selectEl.appendChild(opt);
    }
    if (current && Array.from(selectEl.options).some((o) => o.value === current)) {
      selectEl.value = current;
    }
    notify(`Categorías Streamlabs cargadas (${cats.length}). Selecciona una y guarda.`);
  } catch (err) {
    notify(err.message, true);
  } finally {
    btn.disabled = false;
    btn.textContent = 'Buscar';
  }
}

function renderAccountDropdown(sel, { disableBtn = null, syncUI = null, emptyNoticeEl = null, platformFilter = undefined } = {}) {
  if (!sel) return;
  const previousValue = sel.value;
  sel.innerHTML = '';

  const plat = platformFilter === undefined ? getActivePlatformFilter() : platformFilter;
  const streamable = getStreamableAccounts();
  const accounts = plat ? streamable.filter((a) => a.platform === plat) : streamable;

  if (accounts.length === 0) {
    const platName = plat ? getPlatformDisplayName(plat) : 'tu plataforma';
    const opt = document.createElement('option');
    opt.value = '';
    opt.textContent = plat
      ? `Sin cuentas de ${platName} (Conecta una en Cuentas)`
      : 'Sin cuentas configuradas (Agrega una en Cuentas)';
    sel.appendChild(opt);
    if (disableBtn) disableBtn.disabled = true;
    if (emptyNoticeEl) {
      emptyNoticeEl.style.display = 'flex';
      const targetPlat = plat || 'system';
      emptyNoticeEl.innerHTML = `
        <span>Aún no tienes ninguna cuenta de <strong>${esc(platName)}</strong> configurada.</span>
        <button type="button" class="btn btn-sm btn-primary" data-open-platform="${esc(targetPlat)}" data-open-tab="accounts">
          Conectar cuenta →
        </button>
      `;
    }
    if (syncUI) syncUI();
    return;
  }

  if (disableBtn) disableBtn.disabled = false;
  if (emptyNoticeEl) {
    emptyNoticeEl.style.display = 'none';
    emptyNoticeEl.innerHTML = '';
  }
  for (const acc of accounts) {
    const platName = state.presets[acc.platform]?.name || acc.platform;
    const handle = acc.username ? ` • @${acc.username}` : '';
    const opt = document.createElement('option');
    opt.value = acc.id;
    opt.textContent = `${acc.name} (${platName}${handle})`;
    sel.appendChild(opt);
  }

  if (previousValue && accounts.some((a) => a.id === previousValue)) {
    sel.value = previousValue;
  }
  if (syncUI) syncUI();
}

function renderAccountSelect() {
  renderAccountDropdown(dom.accountSelect, {
    disableBtn: dom.launchStreamBtn,
    syncUI: syncSelectedAccountUI,
    emptyNoticeEl: dom.streamNoAccountNotice
  });
  renderAccountDropdown(dom.monAccountSelect, {
    disableBtn: dom.saveMonitorBtn,
    syncUI: syncMonitorPlatformUI,
    emptyNoticeEl: dom.monNoAccountNotice
  });
  if (dom.discoverTargetAccountSelect) {
    renderAccountDropdown(dom.discoverTargetAccountSelect);
  }
}

function syncSelectedAccountUI() {
  const plat = getActivePlatformFilter();
  const acc = state.accounts.find((a) => a.id === dom.accountSelect.value);
  const isTikTok = plat ? plat === 'tiktok' : Boolean(acc && acc.platform === 'tiktok');
  if (dom.tiktokTitleGroup) dom.tiktokTitleGroup.style.display = isTikTok ? 'block' : 'none';
  if (dom.streamAlertsGroup) dom.streamAlertsGroup.style.display = isTikTok ? 'block' : 'none';
  if (dom.streamAntiRestrictionRow) dom.streamAntiRestrictionRow.style.display = isTikTok ? 'flex' : 'none';
  if (dom.streamAlertsTarget) {
    dom.streamAlertsTarget.placeholder = acc?.username
      ? `Chat @${acc.username} (vacío = automático)`
      : '@usuario TikTok (opcional si no es cuenta TikTok)';
  }
  updateStreamRouteHint();
  if (dom.streamFbLiveKeyNotice) {
    const isFbAcc = Boolean(acc && acc.platform === 'facebook');
    const missingFbKey = isFbAcc && !acc.hasStreamKey;
    if (missingFbKey) {
      dom.streamFbLiveKeyNotice.innerHTML = `
        <span><strong>Falta clave de Facebook Live:</strong> la página "${esc(acc.name)}" aún no tiene Stream Key RTMPS configurada.</span>
        <button type="button" class="btn btn-sm btn-primary" data-open-platform="facebook" data-open-tab="accounts">Configurar Live</button>
      `;
      dom.streamFbLiveKeyNotice.style.display = 'flex';
    } else {
      dom.streamFbLiveKeyNotice.style.display = 'none';
      dom.streamFbLiveKeyNotice.innerHTML = '';
    }
    if (dom.launchStreamBtn && isFbAcc) {
      dom.launchStreamBtn.disabled = missingFbKey;
    }
  }
  renderStreamLaunchError(null);
  window.Projecto9xPro?.refreshAccountsDropdown?.();
  updateLayoutPreview();
  updateAlertsGlobalHints();
}

function syncMonitorPlatformUI() {
  const plat = getActivePlatformFilter();
  const acc = state.accounts.find((a) => a.id === dom.monAccountSelect?.value);
  const isTikTok = plat ? plat === 'tiktok' : Boolean(acc && acc.platform === 'tiktok');
  if (dom.monTikTokFieldsRow) dom.monTikTokFieldsRow.style.display = isTikTok ? 'flex' : 'none';
  if (dom.monAlertsGroup) dom.monAlertsGroup.style.display = isTikTok ? 'block' : 'none';
  updateAlertsGlobalHints();
}

function updateCookieDetectionBox(rawText, boxEl) {
  if (!boxEl) return null;
  const text = String(rawText || '').trim();
  if (!text || !window.TikTokCookieParser) {
    boxEl.innerHTML = '';
    boxEl.className = 'cookies-detect-box hidden';
    return null;
  }

  const res = window.TikTokCookieParser.parseTikTokCookiesInput(text);
  const meta = res.meta || {};
  const chips = [];

  if (res.formatLabel) {
    chips.push(`<span class="cookie-chip">${esc(res.formatLabel)}</span>`);
  }
  if (meta.tiktokCount > 0) {
    chips.push(`<span class="cookie-chip chip-ok">${meta.tiktokCount} cookies TikTok</span>`);
  }
  for (const key of ['sessionid', 'sid_tt', 'ttwid', 'uid_tt']) {
    const present = Array.isArray(meta.presentKeys) && meta.presentKeys.includes(key);
    const expired = Array.isArray(meta.expiredEssential) && meta.expiredEssential.includes(key);
    if (expired) {
      chips.push(`<span class="cookie-chip chip-err">${esc(key)} (expirada)</span>`);
    } else if (present) {
      chips.push(`<span class="cookie-chip chip-ok">${esc(key)} OK</span>`);
    } else if (key === 'sessionid') {
      chips.push(`<span class="cookie-chip chip-warn">${esc(key)} falta</span>`);
    }
  }
  if (meta.region) {
    chips.push(`<span class="cookie-chip">Región: ${esc(meta.region)}${meta.idc ? ` (${esc(meta.idc)})` : ''}</span>`);
  }

  if (res.ok) {
    const warnHtml = (res.warnings && res.warnings.length > 0)
      ? `<div class="cookie-detect-warn">${res.warnings.map(esc).join(' ')}</div>`
      : '';
    boxEl.className = 'cookies-detect-box detect-ok';
    boxEl.innerHTML = `
      <div class="cookie-detect-title">Cookies de TikTok detectadas y listas</div>
      <div class="cookie-detect-chips">${chips.join('')}</div>
      ${warnHtml}
    `;
  } else {
    boxEl.className = 'cookies-detect-box detect-err';
    boxEl.innerHTML = `
      <div class="cookie-detect-title">${esc(res.error || 'Cookies inválidas')}</div>
      ${chips.length > 0 ? `<div class="cookie-detect-chips">${chips.join('')}</div>` : ''}
    `;
  }
  return res;
}

function loadCookieFileIntoTextarea(file, textarea, detectBox, autoSelectTikTok = false) {
  if (!file || !textarea) return;
  const reader = new FileReader();
  reader.onload = () => {
    const content = String(reader.result || '');
    if (autoSelectTikTok && dom.accPlatform && dom.accAuthType) {
      if (dom.accPlatform.value !== 'tiktok' || dom.accAuthType.value !== 'cookies') {
        dom.accPlatform.value = 'tiktok';
        dom.accAuthType.value = 'cookies';
        syncAccountFormFields();
      }
    }
    textarea.value = content;
    const parsed = updateCookieDetectionBox(content, detectBox);
    if (parsed) {
      if (parsed.ok) {
        notify(`Archivo "${file.name}" leído: ${parsed.meta.tiktokCount} cookies TikTok (${parsed.formatLabel}).`);
      } else {
        notify(`Archivo "${file.name}": ${parsed.error}`, true);
      }
    }
  };
  reader.onerror = () => {
    notify(`No se pudo leer el archivo "${file.name}".`, true);
  };
  reader.readAsText(file);
}

function renderAccounts() {
  const activePlat = getActivePlatformFilter();
  const accountsList = getFilteredAccountsForActivePlatform();
  dom.accountsCount.textContent = String(accountsList.length);
  window.Projecto9xGrowth?.refreshAccountsDropdown();
  window.Projecto9xPro?.refreshAccountsDropdown();
  window.Projecto9xRoblox?.refreshAccountsDropdown();
  window.Projecto9xFacebook?.refresh();
  window.Projecto9xHub?.refresh();
  if (accountsList.length === 0) {
    const emptyMsg = activePlat === 'youtube'
      ? 'No tienes cuentas de YouTube Live (RTMP) aún. Pega tu clave RTMP en el formulario de la izquierda para transmitir en vivo.'
      : activePlat === 'facebook'
        ? 'No tienes Páginas de Facebook conectadas aún. Conecta tu Página en el formulario de la izquierda.'
        : activePlat === 'tiktok'
          ? 'No tienes cuentas de TikTok configuradas aún. Agrega una cuenta en el formulario de la izquierda.'
          : 'No hay cuentas configuradas aún. Agrega tu primera cuenta en el formulario de la izquierda.';
    dom.accountsContainer.innerHTML = `<div class="empty-state">${emptyMsg}</div>`;
    return;
  }

  dom.accountsContainer.innerHTML = accountsList.map((acc) => {
    if (isProjectedKidsShortsAccount(acc)) {
      const chKey = acc.ytChannelKey || String(acc.id || '').replace(/^yt-ks-/, '');
      const handleStr = acc.youtubeHandle
        ? (String(acc.youtubeHandle).startsWith('@') ? acc.youtubeHandle : `@${acc.youtubeHandle}`)
        : (acc.username ? `@${String(acc.username).replace(/^@/, '')}` : '');
      const subsNum = Number(acc.subscriberCount);
      const subsStr = Number.isFinite(subsNum) && acc.subscriberCount !== null && acc.subscriberCount !== undefined
        ? `${subsNum.toLocaleString()} subs`
        : '';
      const zdCount = Number(acc.zendriverCookieCount || 0);
      const hasZd = Boolean(acc.hasZendriverCookies || zdCount > 0);
      const isExpired = Boolean(acc.oauthExpired);
      const isQuotaBlocked = Boolean(acc.quotaBlocked);
      const isOAuthOk = Boolean((acc.connected || acc.verified) && !isExpired);

      let badgeClass = 'badge-idle';
      let badgeText = 'Sin conectar';
      if (isQuotaBlocked) {
        badgeClass = 'badge-warn';
        badgeText = 'Cuota pausada';
      } else if (isOAuthOk) {
        badgeClass = 'badge-running';
        badgeText = 'OAuth2 Activo';
      } else if (hasZd) {
        badgeClass = 'badge-warn';
        badgeText = `Respaldo Zendriver (${zdCount})`;
      } else if (isExpired) {
        badgeClass = 'badge-error';
        badgeText = 'OAuth expirado';
      }

      const modeLabel = isOAuthOk
        ? 'OAuth2 YouTube Data API'
        : (hasZd ? `Zendriver Studio (${zdCount} cookies)` : 'OAuth2 pendiente');
      const metaParts = [
        `Canal: <strong>${esc(chKey)}</strong>`,
        handleStr ? esc(handleStr) : '',
        subsStr ? esc(subsStr) : '',
        acc.niche ? esc(acc.niche) : '',
        hasZd ? `Zendriver: ${zdCount} cookies` : ''
      ].filter(Boolean);

      const errMsg = isExpired && acc.lastOAuthError
        ? `<div class="acc-cookie-meta acc-cookie-meta-err">${esc(acc.lastOAuthError)}</div>`
        : (isExpired && !hasZd
          ? `<div class="acc-cookie-meta acc-cookie-meta-err">Token OAuth expirado. Renueva con Google o configura cookies Zendriver en Kids Shorts.</div>`
          : '');
      const quotaMsg = isQuotaBlocked
        ? `<div class="acc-cookie-meta acc-cookie-meta-warn">Cuota YouTube pausada${acc.quotaBlockedUntil ? ` hasta ${esc(formatRelativeTime(acc.quotaBlockedUntil))}` : ''}${acc.lastQuotaError ? ` · ${esc(acc.lastQuotaError)}` : ''}</div>`
        : '';

      return `
        <div class="account-card is-projected-yt" data-acc-id="${esc(acc.id)}" data-source="kids_shorts_oauth" data-readonly="true">
          <div class="acc-head-row">
            <div class="acc-info">
              <div class="acc-title-row">
                <h3>${esc(acc.name || acc.youtubeTitle || chKey)}</h3>
                <span class="tag tag-accent acc-origin-badge">YouTube / Kids Shorts</span>
              </div>
              <div class="acc-sub">
                YouTube Shorts • ${esc(modeLabel)} • Solo lectura (gestionado en Kids Shorts)
              </div>
              <div class="acc-cookie-meta">${metaParts.join(' • ')}</div>
              ${errMsg}
              ${quotaMsg}
            </div>
            <div class="acc-actions">
              <span class="badge ${badgeClass}"><span class="dot"></span>${esc(badgeText)}</span>
              <button type="button" class="btn btn-sm btn-primary btn-acc-yt-oauth" data-id="${esc(acc.id)}" data-channel="${esc(chKey)}">
                ${isExpired ? 'Renovar OAuth' : (isOAuthOk ? 'Reconectar OAuth' : 'Conectar OAuth')}
              </button>
              <button type="button" class="btn btn-sm btn-neutral-sm btn-acc-open-ks" data-id="${esc(acc.id)}" data-channel="${esc(chKey)}">
                Abrir Kids Shorts
              </button>
            </div>
          </div>
        </div>
      `;
    }

    const platName = state.presets[acc.platform]?.name || acc.platform;
    const methodLabel = acc.authType === 'streamlabs'
      ? 'Streamlabs API (Gratis • 0 RapidAPI)'
      : acc.authType === 'cookies'
        ? 'Cookies (Auto-Sala + SEI)'
        : acc.platform === 'facebook' && acc.hasFbToken
          ? `Facebook Page ${acc.fbPageId || ''}${acc.hasStreamKey ? ' + RTMPS' : ' (Reels API)'}`
          : `RTMP Manual (${acc.streamKeyMasked || '****'})`;
    const userLabel = acc.username ? `@${acc.username}` : 'Sin usuario verificado';
    const isGrowthOnlyTikTok = acc.platform === 'tiktok' && Boolean(acc.sessionValid) && !acc.canStream;
    const isErrorStatus = !acc.verified && !isGrowthOnlyTikTok && Boolean(acc.statusText && acc.statusText !== 'Sin verificar');
    const badgeClass = acc.verified ? 'badge-running' : (isGrowthOnlyTikTok ? 'badge-warn' : (isErrorStatus ? 'badge-error' : 'badge-idle'));
    const badgeText = acc.verified
      ? (acc.statusText || 'Lista')
      : (isGrowthOnlyTikTok ? 'Cookies OK • 0→1K (Sin LIVE)' : (acc.statusText || 'Sin verificar'));
    const canVerify = (acc.platform === 'tiktok' && (acc.authType === 'cookies' || acc.authType === 'streamlabs')) ||
      (acc.platform === 'facebook' && acc.hasFbToken && Boolean(acc.fbPageId));
    const isEditOpen = state.openAccountEdits.has(acc.id);

    let cookieMetaHtml = '';
    const ttFol = (acc.platform === 'tiktok' && acc.followersCount !== null && Number.isFinite(Number(acc.followersCount)))
      ? ` • Seguidores: <strong>${Number(acc.followersCount).toLocaleString()}</strong>`
      : '';
    if (acc.platform === 'tiktok' && acc.authType === 'cookies') {
      const cm = acc.cookiesMeta;
      if (cm && cm.tiktokCount > 0) {
        const sessBadge = cm.hasSessionId ? 'sessionid OK' : 'sin sessionid';
        const regionBadge = cm.region ? ` • Región ${esc(cm.region)}${cm.idc ? ` (${esc(cm.idc)})` : ''}` : '';
        cookieMetaHtml = `<div class="acc-cookie-meta">${cm.tiktokCount} cookies en disco • ${sessBadge}${regionBadge}${ttFol}</div>`;
      } else if (!acc.hasCookies) {
        cookieMetaHtml = `<div class="acc-cookie-meta acc-cookie-meta-err">Sin archivo cookies.json en disco</div>`;
      }
    } else if (acc.platform === 'tiktok' && acc.authType === 'streamlabs') {
      const catLabel = acc.streamlabsCategoryName || acc.streamlabsCategory || 'Other (General)';
      const stLabel = acc.applicationStatus ? ` • Solicitud: ${esc(acc.applicationStatus)}` : '';
      cookieMetaHtml = acc.hasStreamlabsToken
        ? `<div class="acc-cookie-meta">Streamlabs ${esc(acc.streamlabsTokenMasked || '****')} • Categoría: ${esc(catLabel)}${stLabel}${ttFol} • 0 RapidAPI</div>`
        : `<div class="acc-cookie-meta acc-cookie-meta-err">Sin archivo streamlabs.json en disco</div>`;
    } else if (acc.platform === 'facebook' && (acc.fbPageId || acc.hasFbToken)) {
      const fol = Number.isFinite(Number(acc.followersCount)) ? ` • ${Number(acc.followersCount).toLocaleString()} seguidores` : '';
      cookieMetaHtml = `<div class="acc-cookie-meta">Graph API v25.0 • Page ID: ${esc(acc.fbPageId || 'pendiente')} • Token: ${esc(acc.fbTokenMasked || 'no configurado')}${fol}</div>`;
    } else if (acc.platform === 'youtube' && acc.ytChannelKey) {
      cookieMetaHtml = `<div class="acc-cookie-meta">Vinculado a Kids Shorts canal: <strong>${esc(acc.ytChannelKey)}</strong></div>`;
    }

    const editBody = acc.authType === 'cookies'
      ? `
        <div class="field acc-edit-cookies-dropzone">
          <label>Reemplazar cookies de TikTok (.json / .txt / Cookie header)</label>
          <input type="file" class="acc-edit-cookies-file file-input" accept=".json,.txt,application/json,text/plain" style="margin-bottom:6px;" />
          <textarea class="acc-edit-cookies" rows="3" placeholder="Pega o arrastra nuevas cookies..."></textarea>
          <div class="acc-edit-cookies-detect cookies-detect-box hidden"></div>
        </div>
      `
      : acc.authType === 'streamlabs'
        ? `
          <div class="field">
            <label>Renovar token Streamlabs (opcional)</label>
            <div class="inline-actions-row">
              <button type="button" class="btn btn-sm btn-accent-sm btn-sl-oauth-edit" data-id="${esc(acc.id)}">Abrir Login Streamlabs</button>
              <span class="acc-edit-sl-status hint">O pega un token nuevo abajo</span>
            </div>
            <div class="acc-edit-sl-oauth-box sl-redirect-box" style="display:none;">
              <div class="inline-actions-row">
                <input type="text" class="acc-edit-sl-callback" placeholder="Pega aquí la URL http://127.0.0.1:...?success=true&code=..." style="flex:1;min-width:200px;" />
                <button type="button" class="btn btn-sm btn-primary btn-sl-exchange-edit" data-id="${esc(acc.id)}">Canjear Código</button>
              </div>
            </div>
            <div class="input-pw-wrap">
              <input type="password" class="acc-edit-sl-token" placeholder="Dejar vacío para conservar el token actual" />
              <button type="button" class="pw-toggle-btn" title="Mostrar u ocultar token" aria-label="Mostrar u ocultar token">${uiIcon('eye')}</button>
            </div>
          </div>
          <div class="field">
            <label>Categoría / Juego Streamlabs</label>
            <div class="inline-actions-row">
              <input type="text" class="acc-edit-sl-cat-query" placeholder="Buscar juego (ej: IRL, Just Chatting, Valorant...)" style="flex:1;min-width:180px;" />
              <button type="button" class="btn btn-sm btn-neutral-sm btn-sl-search-cat" data-id="${esc(acc.id)}">Buscar</button>
            </div>
            <select class="acc-edit-sl-cat-select">
              <option value="${esc(acc.streamlabsCategory || '')}" data-label="${esc(acc.streamlabsCategoryName || 'Other')}">
                ${esc(acc.streamlabsCategoryName || (acc.streamlabsCategory ? acc.streamlabsCategory : 'Other (General)'))}
              </option>
              ${acc.streamlabsCategory ? '<option value="" data-label="Other">Other (General)</option>' : ''}
            </select>
          </div>
        `
        : `
          <div class="field-row">
            <div class="field">
              <label>Servidor RTMP</label>
              <input type="text" class="acc-edit-rtmp" value="${esc(acc.rtmpServer || '')}" />
            </div>
            <div class="field">
              <label>Nueva Stream Key (opcional)</label>
              <div class="input-pw-wrap">
                <input type="password" class="acc-edit-key" placeholder="Dejar vacío para conservar la actual" />
                <button type="button" class="pw-toggle-btn" title="Mostrar u ocultar clave" aria-label="Mostrar u ocultar clave">${uiIcon('eye')}</button>
              </div>
            </div>
          </div>
          ${acc.platform === 'facebook' ? `
            <div class="field-row">
              <div class="field">
                <label>Facebook Page ID (Reels API)</label>
                <input type="text" class="acc-edit-fb-page-id" value="${esc(acc.fbPageId || '')}" placeholder="Ej: 123456789012345" />
              </div>
              <div class="field">
                <label>Page Access Token (opcional)</label>
                <div class="input-pw-wrap">
                  <input type="password" class="acc-edit-fb-token" placeholder="${acc.hasFbToken ? 'Guardado (vacío = conservar)' : 'EAAG...'}" />
                  <button type="button" class="pw-toggle-btn" title="Mostrar u ocultar token" aria-label="Mostrar u ocultar token">${uiIcon('eye')}</button>
                </div>
              </div>
            </div>
          ` : ''}
          ${acc.platform === 'youtube' ? `
            <div class="field">
              <label>Canal Kids Shorts asociado (opcional)</label>
              <select class="acc-edit-yt-key">
                <option value="">Ninguno</option>
                <option value="hades" ${acc.ytChannelKey === 'hades' ? 'selected' : ''}>Hades</option>
                <option value="angel" ${acc.ytChannelKey === 'angel' ? 'selected' : ''}>Angel</option>
                <option value="itskacks" ${acc.ytChannelKey === 'itskacks' ? 'selected' : ''}>Itskacks</option>
              </select>
            </div>
          ` : ''}
        `;

    const accUseVpnVal = acc.useVpn ?? acc.use_vpn;
    const accRouteInfo = resolveRouteFromAccount(null, acc);
    const accRoutePill = formatRoutePillHtml(accRouteInfo.route, accRouteInfo.route);

    return `
      <div class="account-card" data-acc-id="${esc(acc.id)}">
        <div class="acc-head-row">
          <div class="acc-info">
            <h3>${esc(acc.name)}</h3>
            <div class="acc-sub">
              ${esc(platName)} • ${esc(methodLabel)}${acc.platform === 'tiktok' ? ` • ${esc(userLabel)}` : ''} • ${accRoutePill}
            </div>
            ${cookieMetaHtml}
          </div>
          <div class="acc-actions">
            <span class="badge ${badgeClass}"><span class="dot"></span>${esc(badgeText)}</span>
            ${canVerify ? `<button type="button" class="btn btn-sm btn-neutral-sm btn-verify-acc" data-id="${esc(acc.id)}">${uiIcon('refresh')} Verificar</button>` : ''}
            <button type="button" class="btn btn-sm btn-accent-sm btn-edit-acc" data-id="${esc(acc.id)}">${isEditOpen ? `${uiIcon('x')} Cerrar` : `${uiIcon('edit')} Editar`}</button>
            <button type="button" class="btn btn-sm btn-danger-sm btn-delete-acc" data-id="${esc(acc.id)}" title="Eliminar cuenta" aria-label="Eliminar cuenta">${uiIcon('trash')}</button>
          </div>
        </div>
        <div class="account-edit-drawer ${isEditOpen ? 'open' : ''}">
          <div class="field">
            <label>Nombre de la cuenta</label>
            <input type="text" class="acc-edit-name" value="${esc(acc.name)}" />
          </div>
          <div class="field">
            <label>Enrutamiento de red (VPN)</label>
            <select class="acc-edit-use-vpn">
              <option value="" ${accUseVpnVal === null || accUseVpnVal === undefined ? 'selected' : ''}>Automático por plataforma (${acc.platform === 'tiktok' ? 'p9x-vpn' : 'directo'})</option>
              <option value="true" ${accUseVpnVal === true ? 'selected' : ''}>Con VPN (p9x-vpn)</option>
              <option value="false" ${accUseVpnVal === false ? 'selected' : ''}>Sin VPN (directo)</option>
            </select>
          </div>
          ${acc.platform === 'tiktok' ? `
            <div class="field">
              <label>Usuario TikTok (@handle para alertas de chat)</label>
              <input type="text" class="acc-edit-username" value="${esc(acc.username || '')}" placeholder="Ej: tuusuario" />
            </div>
          ` : ''}
          ${editBody}
          <div style="display:flex;gap:8px;justify-content:flex-end;">
            <button type="button" class="btn btn-sm btn-neutral-sm btn-cancel-edit-acc" data-id="${esc(acc.id)}">Cancelar</button>
            <button type="button" class="btn btn-sm btn-accent-sm btn-save-edit-acc" data-id="${esc(acc.id)}">${uiIcon('save')} Guardar Cambios</button>
          </div>
        </div>
      </div>
    `;
  }).join('');
}

async function handleSaveAccount() {
  const name = dom.accName.value.trim();
  const platform = dom.accPlatform.value;
  const authType = platform === 'tiktok' ? dom.accAuthType.value : 'manual';

  if (!name) {
    notify('Escribe un nombre identificador para la cuenta.', true);
    return;
  }

  const rawCookies = dom.accCookiesJson.value.trim();
  const rawStreamlabsToken = dom.accStreamlabsToken?.value.trim() || '';
  const streamlabsCategory = dom.accStreamlabsCategory?.value.trim() || '';

  if (platform === 'tiktok' && authType === 'cookies') {
    if (!rawCookies) {
      notify('Debes pegar o subir un archivo de cookies de TikTok (.json o .txt).', true);
      return;
    }
    if (window.TikTokCookieParser) {
      const check = updateCookieDetectionBox(rawCookies, dom.accCookiesDetectBox);
      if (check && !check.ok) {
        notify(check.error || 'Las cookies de TikTok no son válidas.', true);
        return;
      }
    }
  } else if (platform === 'tiktok' && authType === 'streamlabs') {
    if (!rawStreamlabsToken) {
      notify('Debes iniciar sesión en Streamlabs (canjear código) o pegar el Token OAuth de Streamlabs.', true);
      return;
    }
  }

  dom.saveAccountBtn.disabled = true;
  dom.saveAccountBtn.textContent = 'Guardando y verificando...';

  try {
    const data = await apiJson('/api/accounts', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        name,
        platform,
        authType,
        username: dom.accUsername?.value.trim() || '',
        rtmpServer: dom.accRtmpServer.value.trim(),
        streamKey: dom.accStreamKey.value.trim(),
        fbPageId: dom.accFbPageId?.value.trim() || '',
        fbAccessToken: dom.accFbAccessToken?.value.trim() || '',
        ytChannelKey: dom.accYtChannelKey?.value || '',
        cookiesJson: rawCookies,
        streamlabsToken: rawStreamlabsToken,
        streamlabsCategory,
        useVpn: parseUseVpnValue(dom.accUseVpn?.value)
      })
    });

    state.accounts.push(data.account);
    renderAccounts();
    renderAccountSelect();
    dom.accountSelect.value = data.account.id;
    syncSelectedAccountUI();

    dom.accName.value = '';
    if (dom.accUsername) dom.accUsername.value = '';
    dom.accCookiesFile.value = '';
    dom.accCookiesJson.value = '';
    updateCookieDetectionBox('', dom.accCookiesDetectBox);
    if (dom.accStreamlabsToken) dom.accStreamlabsToken.value = '';
    if (dom.accStreamlabsCategory) dom.accStreamlabsCategory.value = '';
    if (dom.slCallbackUrl) dom.slCallbackUrl.value = '';
    if (dom.slRedirectBox) dom.slRedirectBox.style.display = 'none';
    if (dom.accStreamlabsStatus) dom.accStreamlabsStatus.textContent = 'Autoriza TikTok o pega tu token Bearer';
    dom.accStreamKey.value = '';
    if (dom.accFbPageId) dom.accFbPageId.value = '';
    if (dom.accFbAccessToken) dom.accFbAccessToken.value = '';
    if (dom.accYtChannelKey) dom.accYtChannelKey.value = '';
    if (dom.accUseVpn) dom.accUseVpn.value = '';

    if (data.warning) {
      notify(`Cuenta "${data.account.name}" guardada. ${data.warning}`, true);
    } else {
      notify(`Cuenta "${data.account.name}" agregada y verificada correctamente.`);
    }
  } catch (err) {
    notify(err.message, true);
  } finally {
    dom.saveAccountBtn.disabled = false;
    dom.saveAccountBtn.innerHTML = `${uiIcon('plus')} <span>Guardar Cuenta</span>`;
  }
}

async function handleSaveAccountEdit(id, btn) {
  const existing = state.accounts.find((a) => a.id === id);
  if (isProjectedKidsShortsAccount(existing)) {
    notify('Los canales YouTube de Kids Shorts se gestionan desde OAuth/Zendriver en Kids Shorts.', true);
    return;
  }
  const card = btn.closest('.account-card');
  if (!card) return;

  const name = card.querySelector('.acc-edit-name')?.value.trim() || '';
  if (!name) {
    notify('El nombre de cuenta no puede quedar vacío.', true);
    return;
  }

  const payload = { name };
  const userInput = card.querySelector('.acc-edit-username');
  if (userInput) {
    payload.username = userInput.value.trim();
  }
  const cookiesInput = card.querySelector('.acc-edit-cookies');
  const detectBox = card.querySelector('.acc-edit-cookies-detect');
  if (cookiesInput && cookiesInput.value.trim()) {
    const rawCookies = cookiesInput.value.trim();
    if (window.TikTokCookieParser) {
      const check = updateCookieDetectionBox(rawCookies, detectBox);
      if (check && !check.ok) {
        notify(check.error || 'Las cookies de TikTok no son válidas.', true);
        return;
      }
    }
    payload.cookiesJson = rawCookies;
  }
  const slTokenInput = card.querySelector('.acc-edit-sl-token');
  if (slTokenInput && slTokenInput.value.trim()) {
    payload.streamlabsToken = slTokenInput.value.trim();
  }
  const slCatSelect = card.querySelector('.acc-edit-sl-cat-select');
  if (slCatSelect) {
    payload.streamlabsCategory = slCatSelect.value || '';
    const selOpt = slCatSelect.selectedOptions?.[0];
    payload.streamlabsCategoryName = selOpt?.dataset?.label || selOpt?.textContent?.trim() || 'Other';
  }
  const rtmpInput = card.querySelector('.acc-edit-rtmp');
  if (rtmpInput) {
    payload.rtmpServer = rtmpInput.value.trim();
  }
  const keyInput = card.querySelector('.acc-edit-key');
  if (keyInput && keyInput.value.trim()) {
    payload.streamKey = keyInput.value.trim();
  }
  const fbPageInp = card.querySelector('.acc-edit-fb-page-id');
  if (fbPageInp) {
    payload.fbPageId = fbPageInp.value.trim();
  }
  const fbTokInp = card.querySelector('.acc-edit-fb-token');
  if (fbTokInp && fbTokInp.value.trim()) {
    payload.fbAccessToken = fbTokInp.value.trim();
  }
  const ytKeySel = card.querySelector('.acc-edit-yt-key');
  if (ytKeySel) {
    payload.ytChannelKey = ytKeySel.value || '';
  }
  const useVpnSel = card.querySelector('.acc-edit-use-vpn');
  if (useVpnSel) {
    payload.useVpn = parseUseVpnValue(useVpnSel.value);
  }

  btn.disabled = true;
  btn.textContent = 'Guardando...';
  try {
    const data = await apiJson(`/api/accounts/${encodeURIComponent(id)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });
    const idx = state.accounts.findIndex((a) => a.id === id);
    if (idx !== -1 && data.account) {
      state.accounts[idx] = data.account;
    }
    state.openAccountEdits.delete(id);
    renderAccounts();
    renderAccountSelect();
    if (data.warning) {
      notify(`Cuenta "${data.account?.name || name}" actualizada. ${data.warning}`, true);
    } else {
      notify(`Cuenta "${data.account?.name || name}" actualizada.`);
    }
  } catch (err) {
    notify(err.message, true);
    btn.disabled = false;
    btn.innerHTML = `${uiIcon('save')} Guardar Cambios`;
  }
}

async function handleVerifyAccount(id, btn) {
  btn.disabled = true;
  btn.textContent = 'Verificando...';
  try {
    const data = await apiJson(`/api/accounts/${encodeURIComponent(id)}/verify`, { method: 'POST' });
    const idx = state.accounts.findIndex((a) => a.id === id);
    if (idx !== -1 && data.account) {
      state.accounts[idx] = data.account;
    }
    renderAccounts();
    renderAccountSelect();

    const r = data.result || {};
    if (r.valid && (r.can_stream || r.can_go_live)) {
      notify(`Cuenta @${r.account || r.username || 'TikTok'} verificada: lista para emitir.`);
    } else {
      notify(r.error || `Estado: ${r.status_text || 'No apta para live'}`, true);
    }
  } catch (err) {
    if (err.data?.account) {
      const idx = state.accounts.findIndex((a) => a.id === id);
      if (idx !== -1) {
        state.accounts[idx] = err.data.account;
        renderAccounts();
        renderAccountSelect();
      }
    }
    notify(err.message, true);
    btn.disabled = false;
    btn.innerHTML = `${uiIcon('refresh')} Verificar`;
  }
}

async function handleDeleteAccount(id) {
  const acc = state.accounts.find((a) => a.id === id);
  if (isProjectedKidsShortsAccount(acc)) {
    notify('Los canales YouTube de Kids Shorts se desconectan desde la pestaña Canales de YouTube en Kids Shorts.', true);
    return;
  }
  if (!confirm(`¿Eliminar la cuenta "${acc ? acc.name : id}"?`)) return;

  try {
    const data = await apiJson(`/api/accounts/${encodeURIComponent(id)}`, { method: 'DELETE' });
    state.accounts = state.accounts.filter((a) => a.id !== id);
    state.openAccountEdits.delete(id);
    renderAccounts();
    renderAccountSelect();
    const removedPilots = (data.removedGrowthTargets?.length || 0) + (data.removedFacebookCampaigns?.length || 0);
    notify(removedPilots > 0
      ? `Cuenta eliminada junto con ${removedPilots} campaña(s) del piloto.`
      : 'Cuenta eliminada.');
  } catch (err) {
    notify(err.message, true);
  }
}

// --- Monitors UI (Auto-Restreamer 24/7) ---
function monitorBadgeInfo(m) {
  const rt = m.runtime || {};
  if (rt.state === 'missing_target_account') return { cls: 'badge-error', label: 'Cuenta destino inexistente' };
  if (rt.activeStreamId) return { cls: 'badge-running', label: `En Vivo #${rt.activeStreamId}` };
  if (!m.enabled) return { cls: 'badge-idle', label: 'Pausado' };
  if (rt.state === 'checking') return { cls: 'badge-starting', label: 'Revisando...' };
  if (rt.state === 'busy') return { cls: 'badge-idle', label: 'Cuenta Ocupada' };
  if (rt.state === 'offline') return { cls: 'badge-idle', label: 'Canal Offline' };
  if (rt.state === 'error') return { cls: 'badge-error', label: 'Error al revisar' };
  if (rt.state === 'live') return { cls: 'badge-running', label: 'Canal En Vivo' };
  return { cls: 'badge-starting', label: 'Vigilando 24/7' };
}

function renderMonitors(force = false) {
  const activePlat = getActivePlatformFilter();
  const accMap = new Map(state.accounts.map((a) => [a.id, a]));
  const monitorsList = activePlat
    ? state.monitors.filter((m) => !accMap.has(m.accountId) || accMap.get(m.accountId)?.platform === activePlat)
    : state.monitors;

  if (dom.monitorsCount) dom.monitorsCount.textContent = String(monitorsList.length);
  if (!dom.monitorsContainer) return;

  if (!force && dom.monitorsContainer.querySelector('.monitor-edit-drawer input:focus, .monitor-edit-drawer select:focus')) {
    return;
  }

  const monDrafts = new Map();
  if (!force && state.openMonitorEdits.size > 0) {
    for (const card of dom.monitorsContainer.querySelectorAll('.monitor-card')) {
      const mid = card.dataset.monitorId;
      if (!mid || !state.openMonitorEdits.has(mid)) continue;
      const fields = {};
      for (const el of card.querySelectorAll('[data-mon-field]')) {
        const key = el.getAttribute('data-mon-field');
        fields[key] = el.type === 'checkbox' ? el.checked : el.value;
      }
      monDrafts.set(mid, fields);
    }
  }

  if (monitorsList.length === 0) {
    const platLabel = activePlat ? getPlatformDisplayName(activePlat) : 'tu plataforma';
    dom.monitorsContainer.innerHTML = activePlat
      ? `<div class="empty-state">No hay canales vigilados hacia ${esc(platLabel)} todavía. Configura uno a la izquierda para auto-retransmitir en cuanto empiece un directo.</div>`
      : '<div class="empty-state">No hay canales vigilados todavía. Configura uno a la izquierda para auto-retransmitir en cuanto empiece un directo.</div>';
    return;
  }

  const accOptions = (selectedId) => {
    const pool = activePlat
      ? state.accounts.filter((a) => a.platform === activePlat || a.id === selectedId)
      : state.accounts;
    const placeholder = pool.some((a) => a.id === selectedId)
      ? '' : '<option value="" selected disabled>Selecciona una cuenta destino</option>';
    return placeholder + pool.map((a) => (
      `<option value="${esc(a.id)}" ${a.id === selectedId ? 'selected' : ''}>${esc(a.name)} (${esc(a.platform)})</option>`
    )).join('');
  };

  const topicOptions = (selectedId) => (state.tiktokTopics || []).map((t) => {
    const val = String(t.id ?? t.value ?? '');
    const lbl = t.name || t.label || t.title || val;
    return `<option value="${esc(val)}" ${val === String(selectedId || '5') ? 'selected' : ''}>${esc(lbl)}</option>`;
  }).join('');

  const qualityOptions = (selectedVal) => {
    const entries = Object.entries(state.qualityProfiles || {});
    if (entries.length === 0) {
      return ['720p30', '1080p30', '1080p60'].map((q) => (
        `<option value="${q}" ${q === selectedVal ? 'selected' : ''}>${q}</option>`
      )).join('');
    }
    return entries.map(([id, p]) => (
      `<option value="${esc(id)}" ${id === selectedVal ? 'selected' : ''}>${esc(p?.label || id)}</option>`
    )).join('');
  };

  const styleOptions = (selectedStyle) => {
    const raw = Array.isArray(state.donationStyles) && state.donationStyles.length > 0
      ? state.donationStyles.map((s) => [s.id ?? s.value, s.label || s.name || s.id])
      : [['dark', 'Dark'], ['gold', 'Gold'], ['tiktok', 'TikTok']];
    return raw.map(([id, label]) => (
      `<option value="${esc(id)}" ${String(id) === String(selectedStyle || 'dark') ? 'selected' : ''}>${esc(label)}</option>`
    )).join('');
  };

  dom.monitorsContainer.innerHTML = `<div class="monitors-list">${monitorsList.map((m) => {
    const acc = state.accounts.find((a) => a.id === m.accountId);
    const accLabel = acc ? acc.name : (m.accountId || 'Cuenta');
    const isMonTikTok = acc?.platform === 'tiktok';
    const rt = acc ? (m.runtime || {}) : {
      ...m.runtime, state: 'missing_target_account', lastMessage: 'Cuenta destino inexistente. Edita el monitor y reasigna su cuenta.'
    };
    const badge = monitorBadgeInfo({ ...m, runtime: rt });
    const checkStr = rt.lastCheckedAt ? formatRelativeTime(rt.lastCheckedAt) : 'Pendiente';
    const don = m.donation || {};
    const isErr = rt.state === 'error';
    const isEditOpen = state.openMonitorEdits.has(m.id);
    const alertsOn = m.alertsEnabled !== undefined ? m.alertsEnabled !== false : (m.alerts?.enabled !== false);

    const monTitleVal = m.tiktokTitle || m.titleTemplate || '{title}';
    const monUseVpnVal = m.useVpn ?? m.use_vpn;
    const monRouteInfo = resolveRouteFromAccount(parseUseVpnValue(monUseVpnVal), acc);
    const monRoutePill = formatRoutePillHtml(monRouteInfo.route, monRouteInfo.route);

    return `
      <div class="monitor-card" data-monitor-id="${esc(m.id)}">
        <div class="stream-card-head">
          <div class="stream-title-group">
            <span class="slot-id">${m.enabled ? 'AUTO' : 'PAUSA'}</span>
            <strong>${esc(m.name)}</strong>
            <span class="tag">${esc(accLabel)} • ${esc(m.quality || '720p30')} • ${esc(m.encoder || 'auto')} • c/${esc(m.checkIntervalSec || 60)}s</span>
            ${monRoutePill}
          </div>
          <span class="badge ${badge.cls}"><span class="dot"></span>${esc(badge.label)}</span>
        </div>

        <div class="stream-meta">
          <span>Canal: <a href="${esc(m.channelUrl)}" target="_blank" rel="noopener">${esc(m.channelUrl)}</a></span>
          ${isMonTikTok ? `<span>Título TikTok: <strong>${esc(monTitleVal)}</strong></span>` : ''}
          ${isMonTikTok ? `<span>Categoría: <strong>${esc((state.tiktokTopics || []).find((t) => String(t.id ?? t.value) === String(m.topicId || '5'))?.name || m.topicId || 'Gaming')}</strong></span>` : ''}
          <span>Modo: <strong>${esc(m.mode || 'vertical_blur')}</strong></span>
          <span>Última revisión: <strong>${esc(checkStr)}</strong></span>
          <span>Donaciones: <strong>${don.enabled ? `${esc(don.style || 'dark')} (${esc(don.displayMode || 'periodic')})` : 'Desactivadas'}</strong></span>
          ${isMonTikTok ? `<span>Alertas GIF: <strong>${alertsOn ? (m.alertsTarget ? `Activas (@${esc(m.alertsTarget)})` : 'Activas') : 'Desactivadas'}</strong></span>` : ''}
          ${rt.lastMessage ? `<span${isErr ? ' style="color:var(--accent-red);"' : ''}>${esc(rt.lastMessage)}</span>` : ''}
        </div>

        <div class="stream-actions">
          <button type="button" class="btn btn-sm btn-accent-sm btn-check-monitor" data-id="${esc(m.id)}">${uiIcon('search')} Revisar Ya</button>
          <button type="button" class="btn btn-sm btn-neutral-sm btn-edit-monitor" data-id="${esc(m.id)}">${uiIcon('edit')} Editar</button>
          <button type="button" class="btn btn-sm btn-neutral-sm btn-toggle-monitor" data-id="${esc(m.id)}">
            ${m.enabled ? `${uiIcon('pause')} Pausar` : `${uiIcon('play')} Activar`}
          </button>
          <button type="button" class="btn btn-sm btn-danger-sm btn-delete-monitor" data-id="${esc(m.id)}" title="Eliminar regla" aria-label="Eliminar regla">${uiIcon('trash')}</button>
        </div>

        <div class="monitor-edit-drawer ${isEditOpen ? 'open' : ''}">
          <div class="form-row">
            <div class="form-group col-half">
              <label>Nombre</label>
              <input type="text" data-mon-field="name" value="${esc(m.name)}" />
            </div>
            <div class="form-group col-half">
              <label>URL del Canal (/live)</label>
              <input type="url" data-mon-field="channelUrl" value="${esc(m.channelUrl)}" />
            </div>
          </div>
          <div class="form-row">
            <div class="form-group col-half">
              <label>Cuenta Destino</label>
              <select data-mon-field="accountId">${accOptions(m.accountId)}</select>
            </div>
            <div class="form-group col-half" style="${isMonTikTok ? '' : 'display:none;'}">
              <label>Título TikTok</label>
              <input type="text" data-mon-field="tiktokTitle" value="${esc(monTitleVal)}" />
            </div>
          </div>
          <div class="form-row">
            <div class="form-group col-half" style="${isMonTikTok ? '' : 'display:none;'}">
              <label>Categoría</label>
              <select data-mon-field="topicId">${topicOptions(m.topicId)}</select>
            </div>
            <div class="form-group col-half">
              <label>Formato</label>
              <select data-mon-field="mode">
                <option value="vertical_blur" ${m.mode === 'vertical_blur' ? 'selected' : ''}>Vertical Blur</option>
                <option value="vertical_crop" ${m.mode === 'vertical_crop' ? 'selected' : ''}>Vertical Crop</option>
                <option value="copy" ${m.mode === 'copy' ? 'selected' : ''}>Horizontal 16:9 / Copia directa</option>
              </select>
            </div>
          </div>
          <div class="form-row">
            <div class="form-group col-half">
              <label>Calidad</label>
              <select data-mon-field="quality">${qualityOptions(m.quality || '720p30')}</select>
            </div>
            <div class="form-group col-half">
              <label>Codificador</label>
              <select data-mon-field="encoder">
                <option value="auto" ${(m.encoder || 'auto') === 'auto' ? 'selected' : ''}>Auto (VAAPI)</option>
                <option value="x264" ${m.encoder === 'x264' ? 'selected' : ''}>CPU libx264</option>
              </select>
            </div>
          </div>
          <div class="form-row">
            <div class="form-group col-half">
              <label>Enrutamiento de red (VPN)</label>
              <select data-mon-field="useVpn">
                <option value="" ${monUseVpnVal === null || monUseVpnVal === undefined ? 'selected' : ''}>Heredar de la cuenta</option>
                <option value="true" ${monUseVpnVal === true ? 'selected' : ''}>Con VPN (p9x-vpn)</option>
                <option value="false" ${monUseVpnVal === false ? 'selected' : ''}>Sin VPN (directo)</option>
              </select>
            </div>
            <div class="form-group col-half">
              <label>Revisar cada (seg, mín 30)</label>
              <input type="number" data-mon-field="checkIntervalSec" value="${esc(m.checkIntervalSec || 60)}" min="30" max="600" />
            </div>
          </div>
          <div class="form-row" style="${isMonTikTok ? '' : 'display:none;'}">
            <div class="form-group col-half">
              <label>@Usuario Chat Alertas (opcional)</label>
              <input type="text" data-mon-field="alertsTarget" value="${esc(m.alertsTarget || '')}" placeholder="@usuario TikTok (vacío = cuenta)" />
            </div>
          </div>
          <div class="form-row">
            <div class="form-group col-half" style="${isMonTikTok ? '' : 'display:none;'}">
              <label class="checkbox-container">
                <input type="checkbox" data-mon-field="alertsEnabled" ${alertsOn ? 'checked' : ''} />
                <span>Alertas GIF activas</span>
              </label>
            </div>
            <div class="form-group col-half">
              <label class="checkbox-container">
                <input type="checkbox" data-mon-field="donEnabled" ${don.enabled ? 'checked' : ''} />
                <span>Banner de donación</span>
              </label>
            </div>
          </div>
          <div class="form-group">
            <label>Texto de donación (usa | para rotar)</label>
            <input type="text" data-mon-field="donText" value="${esc(don.text || '')}" />
          </div>
          <div class="form-row">
            <div class="form-group col-half">
              <label>Posición banner</label>
              <select data-mon-field="donPosition">
                <option value="bottom" ${don.position === 'bottom' ? 'selected' : ''}>Abajo</option>
                <option value="center_bottom" ${don.position === 'center_bottom' ? 'selected' : ''}>Centro-Bajo</option>
                <option value="top" ${don.position === 'top' ? 'selected' : ''}>Arriba</option>
              </select>
            </div>
            <div class="form-group col-half">
              <label>Estilo banner</label>
              <select data-mon-field="donStyle">${styleOptions(don.style)}</select>
            </div>
          </div>
          <div class="form-row">
            <div class="form-group col-half">
              <label>Frecuencia</label>
              <select data-mon-field="donDisplayMode">
                <option value="periodic" ${(don.displayMode || 'periodic') === 'periodic' ? 'selected' : ''}>Periódico</option>
                <option value="always" ${don.displayMode === 'always' ? 'selected' : ''}>Fijo</option>
              </select>
            </div>
            <div class="form-group col-half">
              <label>Rotar cada (s)</label>
              <input type="number" data-mon-field="donRotateSec" value="${esc(don.rotateSec || 25)}" min="12" max="600" />
            </div>
          </div>
          <div class="form-row">
            <div class="form-group col-half">
              <label>Intervalo periódico (s)</label>
              <input type="number" data-mon-field="donIntervalSec" value="${esc(don.intervalSec || 180)}" min="15" max="3600" />
            </div>
            <div class="form-group col-half">
              <label>Duración visible (s)</label>
              <input type="number" data-mon-field="donDurationSec" value="${esc(don.durationSec || 25)}" min="5" max="600" />
            </div>
          </div>
          <div class="edit-actions">
            <button type="button" class="btn btn-sm btn-accent-sm btn-save-edit-mon" data-id="${esc(m.id)}">${uiIcon('save')} Guardar Cambios</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-cancel-edit-mon" data-id="${esc(m.id)}">Cancelar</button>
          </div>
        </div>
      </div>
    `;
  }).join('')}</div>`;

  for (const [mid, fields] of monDrafts.entries()) {
    const card = dom.monitorsContainer.querySelector(`.monitor-card[data-monitor-id="${CSS.escape(mid)}"]`);
    if (!card) continue;
    for (const [key, val] of Object.entries(fields)) {
      const el = card.querySelector(`[data-mon-field="${CSS.escape(key)}"]`);
      if (!el) continue;
      if (el.type === 'checkbox') el.checked = Boolean(val);
      else el.value = val;
    }
  }
}

function updateMonitorRuleSummary() {
  const box = document.getElementById('monRuleSummary');
  if (!box) return;
  const src = dom.monChannelUrl?.value?.trim() || 'URL origen pendiente';
  const acc = state.accounts.find((a) => a.id === dom.monAccountSelect?.value);
  const dest = acc ? `${acc.name} (${getPlatformDisplayName(acc.platform)})` : 'Cuenta destino pendiente';
  const interval = Math.max(30, Number(dom.monIntervalSec?.value) || 60);
  box.textContent = `Fuente: ${src} → Destino: ${dest} · Condición: inicia al detectar directo (revisión cada ${interval}s) y se detiene al finalizar.`;
}

async function handleSaveMonitor({ startPaused = false } = {}) {
  const name = dom.monName.value.trim();
  const channelUrl = dom.monChannelUrl.value.trim();
  const accountId = dom.monAccountSelect.value;

  if (!name || !channelUrl || !accountId) {
    notify('Completa nombre, URL del canal (/live) y cuenta destino.', true);
    return;
  }

  const pausedBtn = document.getElementById('saveMonitorPausedBtn');
  dom.saveMonitorBtn.disabled = true;
  if (pausedBtn) pausedBtn.disabled = true;
  dom.saveMonitorBtn.textContent = startPaused ? 'Guardando en pausa...' : 'Activando regla...';

  try {
    const data = await apiJson('/api/monitors', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        name,
        channelUrl,
        accountId,
        enabled: !startPaused,
        titleTemplate: dom.monTitle.value.trim(),
        tiktokTitle: dom.monTitle.value.trim(),
        topicId: dom.monTopic?.value || '5',
        mode: dom.monMode.value,
        quality: dom.monQuality.value,
        encoder: dom.monEncoder?.value || 'auto',
        useVpn: parseUseVpnValue(dom.monUseVpn?.value),
        checkIntervalSec: Math.max(30, Number(dom.monIntervalSec.value) || 60),
        alertsEnabled: dom.monAlertsEnabled ? dom.monAlertsEnabled.checked : true,
        alertsTarget: dom.monAlertsTarget?.value.trim() || '',
        alerts: {
          enabled: dom.monAlertsEnabled ? dom.monAlertsEnabled.checked : true
        },
        donation: {
          enabled: dom.monDonEnabled.checked,
          text: dom.monDonText.value.trim(),
          position: dom.monDonPosition.value,
          style: dom.monDonStyle?.value || 'dark',
          displayMode: dom.monDonDisplayMode?.value || 'periodic',
          rotateSec: Number(dom.monDonRotateSec?.value) || 25,
          intervalSec: Number(dom.monDonInterval?.value) || 180,
          durationSec: Number(dom.monDonDuration?.value) || 25
        }
      })
    });

    if (data.monitor) {
      const idx = state.monitors.findIndex((m) => m.id === data.monitor.id);
      if (idx === -1) state.monitors.unshift(data.monitor);
      else state.monitors[idx] = data.monitor;
      renderMonitors(true);
    }

    dom.monName.value = '';
    dom.monChannelUrl.value = '';
    if (dom.monAlertsTarget) dom.monAlertsTarget.value = '';
    updateMonitorRuleSummary();
    notify(startPaused
      ? `Regla "${data.monitor?.name || name}" guardada en pausa.`
      : `Regla "${data.monitor?.name || name}" activada.`);
  } catch (err) {
    notify(err.message, true);
  } finally {
    dom.saveMonitorBtn.disabled = false;
    if (pausedBtn) pausedBtn.disabled = false;
    dom.saveMonitorBtn.innerHTML = `${uiIcon('plus')} <span>Activar regla</span>`;
  }
}

async function handleSaveMonitorEdit(id, btn) {
  const card = dom.monitorsContainer.querySelector(`.monitor-card[data-monitor-id="${CSS.escape(id)}"]`);
  if (!card) return;
  const val = (field) => card.querySelector(`[data-mon-field="${field}"]`)?.value?.trim() || '';
  const chk = (field) => Boolean(card.querySelector(`[data-mon-field="${field}"]`)?.checked);

  const name = val('name');
  const channelUrl = val('channelUrl');
  if (!name || !channelUrl) {
    notify('Nombre y URL del canal son obligatorios.', true);
    return;
  }

  btn.disabled = true;
  btn.textContent = 'Guardando...';

  try {
    const data = await apiJson(`/api/monitors/${encodeURIComponent(id)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        name,
        channelUrl,
        accountId: val('accountId'),
        titleTemplate: val('tiktokTitle'),
        tiktokTitle: val('tiktokTitle'),
        topicId: val('topicId') || '5',
        mode: val('mode') || 'vertical_blur',
        quality: val('quality') || '720p30',
        encoder: val('encoder') || 'auto',
        useVpn: parseUseVpnValue(val('useVpn')),
        checkIntervalSec: Math.max(30, Number(val('checkIntervalSec')) || 60),
        alertsEnabled: chk('alertsEnabled'),
        alertsTarget: val('alertsTarget'),
        alerts: { enabled: chk('alertsEnabled') },
        donation: {
          enabled: chk('donEnabled'),
          text: val('donText'),
          position: val('donPosition') || 'bottom',
          style: val('donStyle') || 'dark',
          displayMode: val('donDisplayMode') || 'periodic',
          rotateSec: Number(val('donRotateSec')) || 25,
          intervalSec: Number(val('donIntervalSec')) || 180,
          durationSec: Number(val('donDurationSec')) || 25
        }
      })
    });

    if (data.monitor) {
      const idx = state.monitors.findIndex((m) => m.id === id);
      if (idx !== -1) state.monitors[idx] = data.monitor;
    }
    state.openMonitorEdits.delete(id);
    renderMonitors(true);
    notify('Monitor actualizado correctamente.');
  } catch (err) {
    notify(err.message, true);
    btn.disabled = false;
    btn.innerHTML = `${uiIcon('save')} Guardar Cambios`;
  }
}

async function handleToggleMonitor(id, btn) {
  btn.disabled = true;
  try {
    const data = await apiJson(`/api/monitors/${encodeURIComponent(id)}/toggle`, { method: 'PATCH' });
    if (data.monitor) {
      const idx = state.monitors.findIndex((m) => m.id === id);
      if (idx !== -1) state.monitors[idx] = data.monitor;
      renderMonitors();
      notify(`Vigilante ${data.monitor.enabled ? 'activado' : 'pausado'}.`);
    }
  } catch (err) {
    notify(err.message, true);
    btn.disabled = false;
  }
}

async function handleCheckMonitorNow(id, btn) {
  btn.disabled = true;
  btn.textContent = 'Revisando...';
  try {
    const data = await apiJson(`/api/monitors/${encodeURIComponent(id)}/check`, { method: 'POST' });
    if (data.runtime) {
      const idx = state.monitors.findIndex((m) => m.id === id);
      if (idx !== -1) {
        state.monitors[idx] = { ...state.monitors[idx], runtime: data.runtime };
        renderMonitors();
      }
      const rt = data.runtime;
      notify(
        rt.activeStreamId
          ? `¡Canal en vivo! Stream #${rt.activeStreamId} activo.`
          : (rt.lastMessage || 'Revisión completada.')
      );
    } else {
      notify('Revisión completada.');
    }
  } catch (err) {
    notify(err.message, true);
  } finally {
    btn.disabled = false;
    btn.innerHTML = `${uiIcon('search')} Revisar Ya`;
  }
}

async function handleDeleteMonitor(id) {
  const m = state.monitors.find((x) => x.id === id);
  if (!confirm(`¿Eliminar el vigilante "${m ? m.name : id}"?`)) return;
  try {
    await apiJson(`/api/monitors/${encodeURIComponent(id)}`, { method: 'DELETE' });
    state.openMonitorEdits.delete(id);
    state.monitors = state.monitors.filter((x) => x.id !== id);
    renderMonitors();
    notify('Vigilante eliminado.');
  } catch (err) {
    notify(err.message, true);
  }
}

// --- Streams UI ---
function syncDonationFields(enabledEl, areaEl, modeEl, timingEl) {
  if (areaEl && enabledEl) {
    areaEl.style.display = enabledEl.checked ? 'block' : 'none';
  }
  if (timingEl && modeEl) {
    timingEl.style.display = modeEl.value === 'periodic' ? 'flex' : 'none';
  }
}

function syncDanceDeleteButtonState() {
  if (!dom.dpDeleteMusicBtn || !dom.dpMusicSelect) return;
  const current = state.danceMusic.find((t) => t.filename === dom.dpMusicSelect.value);
  dom.dpDeleteMusicBtn.disabled = !current || Boolean(current.isDefault);
}

function renderDanceMusicSelect(selectedTrack = '') {
  if (!dom.dpMusicSelect) return;
  const target = selectedTrack || dom.dpMusicSelect.value;
  const tracks = Array.isArray(state.danceMusic) ? state.danceMusic : [];
  if (tracks.length === 0) {
    dom.dpMusicSelect.innerHTML = '<option value="">Club 128 BPM (Base)</option>';
    syncDanceDeleteButtonState();
    return;
  }
  dom.dpMusicSelect.innerHTML = tracks.map((t) => {
    const label = t.isDefault ? `${t.filename} (Base)` : t.filename;
    return `<option value="${esc(t.filename)}">${esc(label)}</option>`;
  }).join('');
  if (target && tracks.some((t) => t.filename === target)) {
    dom.dpMusicSelect.value = target;
  }
  syncDanceDeleteButtonState();
}

async function handleUploadDanceMusic() {
  const file = dom.dpMusicUploadInput?.files?.[0];
  if (!file) return;
  if (file.size > 12 * 1024 * 1024) {
    notify('La pista de música excede el límite de 12 MB.', true);
    dom.dpMusicUploadInput.value = '';
    return;
  }
  if (dom.dpUploadMusicBtn) dom.dpUploadMusicBtn.disabled = true;
  try {
    const dataBase64 = await readFileAsDataURL(file);
    const data = await apiJson('/api/dance-party/music', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ filename: file.name, dataBase64 })
    });
    if (Array.isArray(data.tracks)) state.danceMusic = data.tracks;
    renderDanceMusicSelect(data.track?.filename || '');
    notify(`Música subida: ${data.track?.filename || file.name}`);
  } catch (err) {
    notify(err.message, true);
  } finally {
    if (dom.dpMusicUploadInput) dom.dpMusicUploadInput.value = '';
    if (dom.dpUploadMusicBtn) dom.dpUploadMusicBtn.disabled = false;
  }
}

async function handleDeleteDanceMusic() {
  const filename = dom.dpMusicSelect?.value || '';
  const track = state.danceMusic.find((t) => t.filename === filename);
  if (!filename || track?.isDefault) {
    notify('No se puede eliminar la pista base del sistema.', true);
    return;
  }
  if (!confirm(`¿Eliminar la pista "${filename}"?`)) return;
  if (dom.dpDeleteMusicBtn) dom.dpDeleteMusicBtn.disabled = true;
  try {
    const data = await apiJson(`/api/dance-party/music/${encodeURIComponent(filename)}`, {
      method: 'DELETE'
    });
    if (Array.isArray(data.tracks)) state.danceMusic = data.tracks;
    renderDanceMusicSelect();
    notify(`Pista eliminada: ${filename}`);
  } catch (err) {
    notify(err.message, true);
  } finally {
    syncDanceDeleteButtonState();
  }
}

async function handleDanceHotSwapStyle(id, styleId, btn) {
  if (!styleId) return;
  if (btn) btn.disabled = true;
  try {
    await apiJson(`/api/streams/${encodeURIComponent(id)}/dance-config`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ style: styleId })
    });
    const st = state.streams.get(id);
    if (st) {
      st.config = st.config || {};
      st.config.danceParty = { ...(st.config.danceParty || {}), style: styleId };
      renderStreams();
    }
    notify(`Estilo 3D cambiado en vivo a "${styleId}".`);
  } catch (err) {
    notify(err.message, true);
  } finally {
    if (btn) btn.disabled = false;
  }
}

async function handleDanceHotSwapHud(id, giftHudMode, giftHudPos, btn) {
  if (!giftHudMode) return;
  if (btn) btn.disabled = true;
  try {
    const patch = { giftHudMode };
    if (giftHudPos) patch.giftHudPos = giftHudPos;
    await apiJson(`/api/streams/${encodeURIComponent(id)}/dance-config`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(patch)
    });
    const st = state.streams.get(id);
    if (st) {
      st.config = st.config || {};
      st.config.danceParty = {
        ...(st.config.danceParty || {}),
        giftHudMode,
        ...(giftHudPos ? { giftHudPos } : {})
      };
      renderStreams();
    }
    const posLabels = { top_left: 'Arriba Izq', top_right: 'Arriba Der', bottom_left: 'Abajo Izq', bottom_right: 'Abajo Der' };
    const modeLbl = giftHudMode === 'floating'
      ? `Flotante (${posLabels[giftHudPos] || 'Abajo Der'})`
      : 'Oculta (Solo Nativo TikTok)';
    notify(`Ventanita actualizada en vivo: ${modeLbl}.`);
  } catch (err) {
    notify(err.message, true);
  } finally {
    if (btn) btn.disabled = false;
  }
}

async function handleDanceTestAction(id, btn) {
  const type = btn.dataset.dpType || 'gift';
  const payload = {
    type,
    user: `@vip_${Math.floor(100 + Math.random() * 899)}`,
    text: btn.dataset.dpText || (type === 'chat' ? 'Awesome party!' : ''),
    count: Number(btn.dataset.dpCount || (type === 'like' ? 5 : 1450)),
    coins: Number(btn.dataset.dpCoins || 1),
    repeatCount: 1,
    giftName: btn.dataset.dpGift || 'Rose'
  };
  btn.disabled = true;
  try {
    await apiJson(`/api/streams/${encodeURIComponent(id)}/dance-test`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });
  } catch (err) {
    notify(err.message, true);
  } finally {
    btn.disabled = false;
  }
}

function updateAlertsGlobalHints() {
  const alCfg = state.alertsConfig || {};
  const globalPaused = alCfg.enabled === false;
  const isDance = dom.modeSelect?.value === 'dance_party';

  if (dom.streamAlertsGlobalHint) {
    const acc = state.accounts.find((a) => a.id === dom.accountSelect?.value);
    const msgs = [];
    if (globalPaused && !isDance) msgs.push('Alertas globales pausadas en la pestaña Alertas Chat.');
    if (isDance) {
      if (acc && acc.platform !== 'tiktok') {
        msgs.push('Pista 3D en cuenta no TikTok: escribe un @usuario TikTok arriba para leer regalos y chat.');
      } else {
        msgs.push('Pista 3D lee automáticamente regalos, likes y comentarios de tu Live TikTok.');
      }
    } else if (acc && acc.platform !== 'tiktok') {
      msgs.push('Cuenta no TikTok: escribe un @usuario TikTok arriba si quieres leer su chat.');
    }
    dom.streamAlertsGlobalHint.textContent = msgs.join(' ');
    dom.streamAlertsGlobalHint.style.display = msgs.length > 0 ? 'block' : 'none';
  }

  if (dom.monAlertsGlobalHint) {
    const monAcc = state.accounts.find((a) => a.id === dom.monAccountSelect?.value);
    const msgs = [];
    if (globalPaused) msgs.push('Alertas globales pausadas en la pestaña Alertas Chat.');
    if (monAcc && monAcc.platform !== 'tiktok') {
      msgs.push('ℹ️ Cuenta no TikTok: indica un @usuario TikTok arriba para leer su chat.');
    }
    dom.monAlertsGlobalHint.textContent = msgs.join(' ');
    dom.monAlertsGlobalHint.style.display = msgs.length > 0 ? 'block' : 'none';
  }
}

async function handleDanceLiveTeamsUpdate(id, btn) {
  const card = btn?.closest('.stream-card');
  const teamA = card?.querySelector('.dp-live-team-a')?.value.trim().slice(0, 12) || '';
  const teamB = card?.querySelector('.dp-live-team-b')?.value.trim().slice(0, 12) || '';
  if (btn) btn.disabled = true;
  try {
    await apiJson(`/api/streams/${encodeURIComponent(id)}/dance-config`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ teamA, teamB })
    });
    const st = state.streams.get(id);
    if (st) {
      st.config = st.config || {};
      st.config.danceParty = { ...(st.config.danceParty || {}), teamA, teamB };
    }
    notify(`Facciones actualizadas en vivo: ${teamA || 'ROJO'} vs ${teamB || 'AZUL'}.`);
  } catch (err) {
    notify(err.message, true);
  } finally {
    if (btn) btn.disabled = false;
  }
}

const WAR_GIFT_DEFAULT_LABELS = {
  faction_war: {
    es: { rose: '2x Tanques', finger_heart: 'Helicoptero', headphones: '5x Misiles', doughnut: 'Titan Mecha', hand_hearts: 'Bomba Nuke' },
    en: { rose: '2x Tanks', finger_heart: 'Gunship', headphones: '5x Missiles', doughnut: '2X Titan', hand_hearts: 'Nuke Drop' }
  },
  royale: {
    es: { rose: 'Laser + Rev', finger_heart: 'Escudo Oro', headphones: 'Tormenta', doughnut: 'Titan 2X', hand_hearts: 'Meteoro Dios' },
    en: { rose: 'Laser + Rev', finger_heart: 'Gold Shield', headphones: 'Shockwave', doughnut: '2X Titan', hand_hearts: 'Meteor God' }
  },
  goku_live: {
    es: { rose: 'Saludo + Ki', finger_heart: 'Super Saiyajin', headphones: 'Kamehameha', doughnut: 'SSJ Blue', hand_hearts: 'Genkidama UI' },
    en: { rose: 'Greet + Ki', finger_heart: 'Super Saiyan', headphones: 'Kamehameha', doughnut: 'SSJ Blue', hand_hearts: 'Spirit Bomb UI' }
  }
};

function getGiftLabelsFromForm() {
  const keys = ['rose', 'finger_heart', 'headphones', 'doughnut', 'hand_hearts'];
  const out = {};
  for (const k of keys) {
    const v = dom[`dpGiftLabel_${k}`]?.value?.trim().slice(0, 20) || '';
    if (v) out[k] = v;
  }
  return out;
}

function setGiftLabelsToForm(labels) {
  const keys = ['rose', 'finger_heart', 'headphones', 'doughnut', 'hand_hearts'];
  const src = (labels && typeof labels === 'object') ? labels : {};
  for (const k of keys) {
    const inp = dom[`dpGiftLabel_${k}`];
    if (inp) inp.value = String(src[k] || '').trim().slice(0, 20);
  }
}

function getNativeGoalTargetsFromForm() {
  const readNum = (el, def) => {
    const n = Number(el?.value);
    return Number.isFinite(n) && n >= 1 ? Math.max(1, Math.min(9999, Math.round(n))) : def;
  };
  return {
    rose: readNum(dom.dpGoalTarget_rose, 50),
    finger_heart: readNum(dom.dpGoalTarget_finger_heart, 15),
    doughnut: readNum(dom.dpGoalTarget_doughnut, 5)
  };
}

function buildAutoNativeGoalDesc() {
  const lang = dom.dpLangSelect?.value === 'en' ? 'en' : 'es';
  return lang === 'en' ? 'Interactive Community LIVE Goal' : 'Meta de la comunidad en vivo';
}

function syncWar3dVisualSelectors() {
  const style = dom.dpStyleSelect?.value || 'faction_war';
  const lang = dom.dpLangSelect?.value === 'en' ? 'en' : 'es';
  const rawMode = dom.dpGiftHudSelect?.value || 'floating';
  const hudMode = rawMode === 'hidden' ? 'hidden' : 'floating';
  const hudPos = dom.dpGiftHudPos?.value || 'bottom_right';

  if (dom.dpModeGrid) {
    for (const tile of dom.dpModeGrid.querySelectorAll('.war3d-mode-tile')) {
      const isSelected = tile.dataset.warStyle === style;
      tile.classList.toggle('active', isSelected);
      tile.setAttribute('aria-checked', isSelected ? 'true' : 'false');
    }
  }
  if (dom.dpHudPosGrid) {
    for (const btn of dom.dpHudPosGrid.querySelectorAll('.war3d-pos-btn')) {
      const m = btn.dataset.hudMode || 'floating';
      const p = btn.dataset.hudPos || 'top_left';
      const isAct = m === 'floating' ? (hudMode === 'floating' && hudPos === p) : (hudMode === m);
      btn.classList.toggle('active', isAct);
    }
  }
  if (dom.dpGiftEditorWrap) {
    dom.dpGiftEditorWrap.style.display = hudMode === 'hidden' ? 'none' : '';
  }
  if (dom.dpNativeGoalBox && dom.dpNativeGiftGoal) {
    dom.dpNativeGoalBox.style.display = dom.dpNativeGiftGoal.checked ? '' : 'none';
  }
  const variant = style === 'faction_war' ? 'faction_war' : (style === 'goku_live' ? 'goku_live' : 'royale');
  const defs = WAR_GIFT_DEFAULT_LABELS[variant][lang];
  for (const k of ['rose', 'finger_heart', 'headphones', 'doughnut', 'hand_hearts']) {
    const inp = dom[`dpGiftLabel_${k}`];
    if (inp) inp.placeholder = defs[k];
  }
  if (dom.dpGiftHudTitle) {
    dom.dpGiftHudTitle.placeholder = lang === 'en' ? 'GIFT ACTIONS' : 'ACCIONES EN VIVO';
  }
  if (dom.dpNativeGoalDesc) {
    dom.dpNativeGoalDesc.placeholder = buildAutoNativeGoalDesc();
  }
}

function setWarPreview3dStatus(message, { isError = false, showRetry = true, retryLabel = 'Ver vista previa' } = {}) {
  if (!dom.dpPreview3dStatus) return;
  dom.dpPreview3dStatus.className = `war3d-preview-status${isError ? ' is-error' : ''}`;
  dom.dpPreview3dStatus.style.display = 'flex';
  dom.dpPreview3dStatus.innerHTML = `
    <span>${esc(message)}</span>
    ${showRetry ? `<button type="button" id="dpPreview3dRetryBtn" class="btn btn-sm btn-accent-sm">${esc(retryLabel)}</button>` : ''}
  `;
  dom.dpPreview3dRetryBtn = document.getElementById('dpPreview3dRetryBtn');
  dom.dpPreview3dRetryBtn?.addEventListener('click', handleLoadWarPreview3D);
}

async function handleLoadWarPreview3D() {
  if (!dom.dpPreview3dBtn || !dom.dpPreview3dWrap || !dom.dpPreview3dImg) return;
  const style = dom.dpStyleSelect?.value || 'faction_war';
  const lang = dom.dpLangSelect?.value === 'en' ? 'en' : 'es';
  const teamA = dom.dpTeamA?.value.trim().slice(0, 12) || '';
  const teamB = dom.dpTeamB?.value.trim().slice(0, 12) || '';
  const giftHudMode = dom.dpGiftHudSelect?.value === 'hidden' ? 'hidden' : 'floating';
  const giftHudPos = dom.dpGiftHudPos?.value || 'bottom_right';
  const giftHudTitle = dom.dpGiftHudTitle?.value.trim().slice(0, 24) || '';
  const giftLabels = getGiftLabelsFromForm();
  dom.dpPreview3dBtn.disabled = true;
  dom.dpPreview3dBtn.textContent = 'Generando vista previa...';
  dom.dpPreview3dWrap.style.display = 'block';
  dom.dpPreview3dImg.hidden = true;
  setWarPreview3dStatus('Generando vista previa de la escena seleccionada...', { showRetry: false });
  try {
    const vtuberProfile = window.Projecto9xVtuber?.getSelectedProfileId?.() || 'default';
    const params = { style, lang, teamA, teamB, giftHudMode, giftHudPos, giftHudTitle, vtuberProfile, _t: String(Date.now()) };
    if (Object.keys(giftLabels).length > 0) params.giftLabels = JSON.stringify(giftLabels);
    const qs = new URLSearchParams(params);
    const res = await fetch(`/api/dance-party/preview?${qs.toString()}`, { credentials: 'same-origin' });
    if (!res.ok) throw new Error(`No se pudo generar la vista previa 3D (HTTP ${res.status}).`);
    const blob = await res.blob();
    if (!blob || blob.size === 0) throw new Error('El servidor devolvió un frame vacío para esta escena.');
    const url = URL.createObjectURL(blob);
    await new Promise((resolve, reject) => {
      const probe = new Image();
      probe.onload = () => {
        if (probe.naturalWidth > 0 && probe.naturalHeight > 0) resolve();
        else reject(new Error('La imagen de vista previa llegó sin dimensiones válidas.'));
      };
      probe.onerror = () => reject(new Error('No se pudo decodificar la imagen de vista previa 3D.'));
      probe.src = url;
    });
    if (dom.dpPreview3dImg.dataset.objUrl) {
      try { URL.revokeObjectURL(dom.dpPreview3dImg.dataset.objUrl); } catch {}
    }
    dom.dpPreview3dImg.dataset.objUrl = url;
    dom.dpPreview3dImg.src = url;
    dom.dpPreview3dImg.hidden = false;
    if (dom.dpPreview3dStatus) dom.dpPreview3dStatus.style.display = 'none';
    dom.dpPreview3dWrap.style.display = 'block';
  } catch (err) {
    dom.dpPreview3dImg.hidden = true;
    setWarPreview3dStatus(err?.message || 'Error generando la vista previa 3D.', {
      isError: true,
      showRetry: true,
      retryLabel: 'Reintentar vista previa'
    });
    notify(err.message, true);
  } finally {
    dom.dpPreview3dBtn.disabled = false;
    dom.dpPreview3dBtn.textContent = 'Ver vista previa';
  }
}

const DANCE_STYLE_GUIDES = {
  faction_war: 'Teatro de Guerra 3D (Táctico): 4 Búnkeres destruibles protegen el escudo del HQ, Sector Central capturable lanza Jets F-35 y contadores reales (Infantería AT > Tanques > Búnkeres, Apache > Tanques). Chat elige bando/flanco (IZQ/DER/CURA), Likes cargan suministros y regalos ejecutan apoyo 100% garantizado con escudo y tu @Nombre.',
  arena_royale: 'Batalla Campal 3D (GPU): Tanques MBT, artillería MLRS y Colosos blindados luchan en una isla táctica fortificada con tormenta que se cierra. Likes curan/turbo y regalos activan Láser, Escudo, Tormenta o Coloso 2X.',
  king_duel: 'Asedio a la Fortaleza 3D (1vN): El Rey pilota un Coloso Blindado en la ciudadela central mientras oleadas de tanques lo rodean. Quien lo derribe o done 20+ monedas toma el trono.',
  spinner_clash: 'Beyblade Xtreme 3D (GPU): 5 estadios 3D que cambian cada ronda (Cyber X-Rail, Volcán Magma, Glaciar Hielo, Reactor Tormenta y Coliseo 24K), 5 diseños de Beyblade únicos por @usuario, lanzamiento "LET IT RIP!" visible, Riel X-Dash, Burst Finish en 3 piezas y evolución automática con Likes y Regalos.',
  club_plaza: 'VIP Club: Trono Rey (100+ monedas) con escudo anti-destrono de 30s, Cabina DJ (20+) y Podio Top 3 Whales.',
  goku_live: 'Goku Interactivo Anime: Goku animado en tiempo real saluda con la mano a CADA persona que entra al LIVE, conversa con el chat usando IA + voz TTS sincronizada con sus labios y globo manga, y se transforma (Super Saiyajin, SSJ Blue, Kamehameha y Genkidama Ultra Instinto) con Likes y Regalos.',
  vtuber_flow: 'VTuber IA Realista (Google Flow / Veo 3): Usa tus 5 loops de persona real (idle, wave, talk, happy, hype) con transiciones suaves, saluda con voz IA a cada persona que entra, conversa con el chat usando tu LLM local + voz clonada y muestra subtítulos sincronizados en vivo.'
};

function updateDanceStyleGuide() {
  if (!dom.dpStyleGuide || !dom.dpStyleSelect) return;
  const st = dom.dpStyleSelect.value || 'faction_war';
  const isWarScene = ['faction_war', 'arena_royale', 'king_duel', 'spinner_clash'].includes(st);
  const isVtuber = st === 'vtuber_flow';
  dom.dpStyleGuide.textContent = DANCE_STYLE_GUIDES[st] || DANCE_STYLE_GUIDES.faction_war;
  if (dom.dpTeamsRow) {
    dom.dpTeamsRow.style.display = st === 'faction_war' ? 'block' : 'none';
  }
  const vtBox = document.getElementById('vtuberStudioBox');
  if (vtBox) {
    vtBox.style.display = isVtuber ? 'block' : 'none';
  }
  if (dom.dpAmbientBotsWrap) {
    dom.dpAmbientBotsWrap.style.display = isWarScene ? 'inline-flex' : 'none';
  }
  if (dom.dpSfxLabel) {
    dom.dpSfxLabel.textContent = isWarScene ? 'Sonidos SFX de Guerra en vivo' : 'Sonidos SFX interactivos en vivo';
  }
  if (dom.dpWarGiftSection) {
    dom.dpWarGiftSection.style.display = isVtuber ? 'none' : '';
  }
  if (dom.dpWarGoalSection) {
    const plat = getActivePlatformFilter();
    const selAcc = state.accounts.find((a) => a.id === dom.accountSelect?.value);
    const isTikTok = plat ? plat === 'tiktok' : (!selAcc || selAcc.platform === 'tiktok');
    dom.dpWarGoalSection.style.display = isTikTok ? '' : 'none';
  }
  syncWar3dVisualSelectors();
}

const CLIENT_POLICY_PATTERNS = [
  { re: /\b(casino|bet365|1xbet|apuesta[s]?|gambl(?:ing|e)|roulette|slots?|tragaperras)\b/i, msg: 'Evita términos de apuestas/casino (TikTok LIVE restringe salas).' },
  { re: /\b(cashapp|paypal\s*giveaway|sorteo\s*de\s*dinero|free\s*money|gana\s*dinero\s*ya|regala\s*para\s*ganar\s*dinero)\b/i, msg: 'Evita prometer dinero o sorteos financieros en vivo.' },
  { re: /\b(follow\s*(?:x|for|por)\s*follow|sub4sub|f4f|sigueme\s*y\s*te\s*sigo)\b/i, msg: 'Evita "follow for follow" o sub4sub (spam de engagement).' },
  { re: /\b(d[oó]name|reg[aá]lame|m[aá]ndame|env[ií]ame)\s+(?:una?\s+)?(rosa|flor|regalo|regalos|monedas?|le[oó]n|galaxia|universo)\b|\b(send\s+(?:me\s+)?(?:roses?|gifts?|coins?)|gift\s+me)\b/i, msg: 'Evita pedir regalos/flores directamente (causa suspensión de gifting en TikTok LIVE).' },
  { re: /\b(s[ií]gue(?:me|nos)?\s+para\s+(?:llegar\s+a\s+1k|activar\s+live|desbloquear\s+live)|parte\s*2\s+en\s+(?:live|vivo))\b/i, msg: 'Evita pedir seguidores para 1K/LIVE (penalización algorítmica).' },
  { re: /\b(all\s+missions?\s+24\s*\/\s*7|24\s*\/\s*7\s*(?:live|en\s*vivo)?)\b/i, msg: 'Evita "24/7 LIVE" en el título (TikTok lo marca como contenido reproducido).' }
];

function checkLivePolicyGuard() {
  if (!dom.policyWarningBox) return;
  const text = `${dom.tiktokTitle?.value || ''} ${dom.donText?.value || ''}`;
  const hits = [];
  for (const r of CLIENT_POLICY_PATTERNS) {
    if (r.re.test(text)) hits.push(r.msg);
  }
  if (hits.length === 0) {
    dom.policyWarningBox.style.display = 'none';
    dom.policyWarningBox.textContent = '';
    return;
  }
  dom.policyWarningBox.textContent = `⚠️ Alerta Política TikTok LIVE: ${hits.join(' ')}${dom.antiRestrictionChk?.checked ? ' (Se sanitizará al iniciar)' : ''}`;
  dom.policyWarningBox.style.display = 'block';
}

function updateLayoutPreview() {
  if (!dom.layoutPreviewCanvas) return;
  const mode = dom.modeSelect?.value || 'vertical_blur';
  const isDance = mode === 'dance_party';
  const dpStyle = dom.dpStyleSelect?.value || 'faction_war';
  if (!isDance) state.lastRestreamMode = mode;
  if (isDance && dom.tiktokTopic && dom.tiktokTopic.value === '42') {
    if (Array.from(dom.tiktokTopic.options).some((o) => o.value === '5')) {
      dom.tiktokTopic.value = '5';
    }
  }

  if (dom.sourceKindSwitch) {
    for (const btn of dom.sourceKindSwitch.querySelectorAll('.kind-btn')) {
      const active = btn.dataset.kind === (isDance ? 'dance_party' : 'restream');
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-pressed', active ? 'true' : 'false');
    }
  }
  if (dom.streamsContainer && getFilteredStreamsForActivePlatform().length === 0) {
    renderStreams();
  }

  if (dom.sourceUrlGroup) dom.sourceUrlGroup.style.display = isDance ? 'none' : '';
  if (dom.sourceUrl) dom.sourceUrl.required = !isDance;
  if (dom.dancePartyBox) dom.dancePartyBox.style.display = isDance ? 'block' : 'none';
  if (dom.streamDonationBox) dom.streamDonationBox.style.display = isDance ? 'none' : '';
  if (dom.restreamLiveGoalBox) {
    const plat = getActivePlatformFilter();
    const selAcc = state.accounts.find((a) => a.id === dom.accountSelect?.value);
    const isTikTokCookies = (plat ? plat === 'tiktok' : selAcc?.platform === 'tiktok') && selAcc?.authType !== 'streamlabs' && selAcc?.authType !== 'manual';
    dom.restreamLiveGoalBox.style.display = (!isDance && isTikTokCookies) ? 'block' : 'none';
    if (dom.rsNativeGoalBody && dom.rsNativeGiftGoal) {
      dom.rsNativeGoalBody.style.display = dom.rsNativeGiftGoal.checked ? '' : 'none';
    }
  }
  updateDanceStyleGuide();

  const ratioCls = isDance
    ? 'ratio-dance'
    : (mode === 'copy' ? 'ratio-horizontal' : (mode === 'vertical_crop' ? 'ratio-crop' : 'ratio-vertical'));
  dom.layoutPreviewCanvas.className = `layout-preview-canvas ${ratioCls}`;

  const dpShortMap = {
    faction_war: 'GUERRA BASES 3D',
    arena_royale: 'TANQUES PVP 3D',
    king_duel: 'FORTALEZA REY',
    spinner_clash: 'TROMPOS 3D',
    club_plaza: 'PISTA 3D · VIP',
    goku_live: 'GOKU EN VIVO',
    vtuber_flow: 'VTUBER IA'
  };
  const fgEl = dom.layoutPreviewCanvas.querySelector('.lp-video-fg');
  if (fgEl) {
    fgEl.textContent = isDance ? (dpShortMap[dpStyle] || 'SHOW 3D') : 'VIDEO';
  }

  const labelMap = {
    vertical_blur: 'Vertical 9:16 con fondo blur',
    vertical_crop: 'Vertical 9:16 con recorte centrado',
    copy: 'Horizontal 16:9 / copia directa',
    dance_party: `Show Interactivo 9:16 (${dpStyle.replace('_', ' ').toUpperCase()})`
  };
  if (dom.layoutPreviewLabel) {
    dom.layoutPreviewLabel.textContent = labelMap[mode] || mode;
  }

  const donOn = !isDance && Boolean(dom.donEnabled?.checked);
  if (dom.lpDonBanner) {
    dom.lpDonBanner.style.display = donOn ? 'block' : 'none';
    const donPos = dom.donPosition?.value || 'bottom';
    dom.lpDonBanner.style.top = donPos === 'top' ? '6px' : 'auto';
    dom.lpDonBanner.style.bottom = donPos === 'center_bottom' ? '30%' : (donPos === 'top' ? 'auto' : '8px');
  }

  const alCfg = state.alertsConfig || {};
  const alOn = !isDance && (dom.streamAlertsEnabled ? dom.streamAlertsEnabled.checked : true) && alCfg.enabled !== false;
  if (dom.lpAlertBadge) {
    dom.lpAlertBadge.style.display = alOn ? 'block' : 'none';
    const pos = alCfg.position || 'top_center';
    dom.lpAlertBadge.style.top = 'auto';
    dom.lpAlertBadge.style.bottom = 'auto';
    dom.lpAlertBadge.style.left = 'auto';
    dom.lpAlertBadge.style.right = 'auto';
    dom.lpAlertBadge.style.transform = 'none';

    if (pos === 'top_left') {
      dom.lpAlertBadge.style.top = '8px';
      dom.lpAlertBadge.style.left = '6px';
    } else if (pos === 'top_right') {
      dom.lpAlertBadge.style.top = '8px';
      dom.lpAlertBadge.style.right = '6px';
    } else if (pos === 'center') {
      dom.lpAlertBadge.style.top = '50%';
      dom.lpAlertBadge.style.left = '50%';
      dom.lpAlertBadge.style.transform = 'translate(-50%, -50%)';
    } else if (pos === 'bottom_center') {
      dom.lpAlertBadge.style.bottom = '28px';
      dom.lpAlertBadge.style.left = '50%';
      dom.lpAlertBadge.style.transform = 'translateX(-50%)';
    } else {
      dom.lpAlertBadge.style.top = '8px';
      dom.lpAlertBadge.style.left = '50%';
      dom.lpAlertBadge.style.transform = 'translateX(-50%)';
    }
  }

  if (dom.layoutPreviewWarn) {
    const needsTranscode = mode === 'copy' && (donOn || (!isRustPanel() && alOn && alCfg.burnIn !== false));
    if (needsTranscode) {
      dom.layoutPreviewWarn.textContent = 'Copia Directa (16:9 passthrough) requiere recodificar en 16:9 VAAPI si el Banner de donación está activo.';
      dom.layoutPreviewWarn.style.display = 'block';
    } else {
      dom.layoutPreviewWarn.style.display = 'none';
    }
  }
  updateAlertsGlobalHints();
}

function syncDonationFormFields() {
  syncDonationFields(dom.donEnabled, dom.donSettingsArea, dom.donDisplayMode, dom.donTimingRow);
  updateLayoutPreview();
}

function syncMonitorDonationFields() {
  syncDonationFields(dom.monDonEnabled, dom.monDonSettingsArea, dom.monDonDisplayMode, dom.monDonTimingRow);
}

function statusBadgeInfo(status) {
  switch (status) {
    case 'running': return { cls: 'badge-running', label: 'En Vivo' };
    case 'checking': return { cls: 'badge-starting', label: 'Verificando...' };
    case 'starting': return { cls: 'badge-starting', label: 'Iniciando...' };
    case 'reconnecting': return { cls: 'badge-starting', label: 'Reconectando...' };
    case 'stopping': return { cls: 'badge-starting', label: 'Deteniendo...' };
    case 'finished': return { cls: 'badge-idle', label: 'Finalizado' };
    case 'error': return { cls: 'badge-error', label: 'Error' };
    default: return { cls: 'badge-idle', label: 'Detenido' };
  }
}

function storeStreamSnapshot(stream) {
  if (!stream?.id) return;
  const account = state.accounts.find((entry) => entry.id === (stream.accountId ?? stream.config?.accountId));
  const mergedConfig = {
    accountId: stream.accountId ?? stream.config?.accountId,
    accountName: stream.accountName ?? stream.config?.accountName ?? account?.name,
    accountAuthType: account?.authType ?? stream.config?.accountAuthType,
    platform: stream.platform ?? stream.config?.platform ?? account?.platform,
    mode: stream.mode ?? stream.config?.mode,
    quality: stream.quality ?? stream.config?.quality,
    sourceUrl: stream.sourceUrl ?? stream.config?.sourceUrl,
    tiktokTitle: stream.title ?? stream.config?.tiktokTitle,
    ...(stream.config || {})
  };
  if (mergedConfig.donation == null && typeof stream.donationPaused === 'boolean') {
    mergedConfig.donation = { enabled: !stream.donationPaused, text: '' };
  }
  const listenPort = stream.listenPort ?? stream.seiPort ?? null;
  const inferredRoute = stream.effectiveRoute
    || (mergedConfig.useVpn === true ? 'p9x-vpn' : (mergedConfig.useVpn === false ? 'direct' : (listenPort ? 'p9x-vpn' : resolveRouteFromAccount(null, account).route)));
  stream = {
    ...stream,
    listenPort,
    requestedRoute: stream.requestedRoute || inferredRoute,
    effectiveRoute: stream.effectiveRoute || inferredRoute,
    extraRoutes: Array.isArray(stream.extraRoutes) ? stream.extraRoutes : [],
    config: mergedConfig,
    stats: {
      ...(stream.stats || {}),
      bitrate: stream.stats?.bitrate ?? stream.stats?.bitrateKbps,
      uptimeSeconds: stream.stats?.uptimeSeconds ?? stream.stats?.uptimeSec
    }
  };
  trackDonationCapability(stream);
  state.streams.set(stream.id, stream);
}

function trackDonationCapability(s) {
  if (s?.id && (s?.config?.donation?.enabled || s?.hasDrawtextFilter)) {
    state.donationCapableStreams.add(s.id);
  }
}

function buildStreamCardHtml(s) {
  const badge = statusBadgeInfo(s.status);
  const active = ['running', 'starting', 'checking', 'reconnecting', 'stopping'].includes(s.status);
  const canRelaunch = ['idle', 'stopped', 'finished', 'error'].includes(s.status);
  const cfg = s.config || {};
  const isDance = cfg.mode === 'dance_party';
  const platName = state.presets[cfg.platform]?.name || cfg.platform || 'custom';
  const stats = s.stats || {};
  const isLogsOpen = state.openLogs.has(s.id);
  const don = cfg.donation || {};
  const canLiveDonation = Boolean(don.enabled || s.hasDrawtextFilter || state.donationCapableStreams.has(s.id) || (isDance && s.status === 'running'));
  const alertsTargetNote = cfg.alertsTarget ? ` (@${cfg.alertsTarget})` : '';
  const alertsOn = cfg.alerts?.enabled !== false;
  const alertsBadge = isDance
    ? `Chat & Regalos 3D${alertsTargetNote}`
    : (s.alertsBurnIn
      ? `Burn-In Video + OBS${alertsTargetNote}`
      : (alertsOn ? `Overlay OBS${alertsTargetNote}` : 'Alertas Off'));

  const roomLink = s.tiktokSession?.shareUrl
    ? `<a href="${esc(s.tiktokSession.shareUrl)}" target="_blank" rel="noopener">Sala TikTok (${esc(s.tiktokSession.roomId || '')})</a>`
    : '';
  const isTikTokCookiesStream = cfg.platform === 'tiktok' && (cfg.accountAuthType === 'cookies' || Boolean(s.tiktokSession?.roomId));
  const lgCfg = cfg.liveGoal || (isDance && cfg.danceParty ? {
    enabled: cfg.danceParty.nativeGiftGoal !== false,
    description: cfg.danceParty.nativeGoalDesc || ''
  } : null);
  const liveGoalBadge = isTikTokCookiesStream
    ? (s.tiktokSession?.liveGoalOk
      ? (s.tiktokSession.liveGoalPinned
        ? `<span>🎯 <strong>LIVE Goal FIJADO</strong> (${esc(s.tiktokSession.liveGoalId || 'OK')})</span>`
        : `<span>🎯 <strong>LIVE Goal ONGOING</strong> (${esc(s.tiktokSession.liveGoalId || 'OK')})</span>`)
      : (lgCfg?.enabled
        ? `<span>🎯 LIVE Goal: <strong>${s.tiktokSession?.liveGoalError ? 'Reintentando en vivo' : 'Activando...'}</strong></span>`
        : `<span>🎯 LIVE Goal: Off</span>`))
    : '';

  const errFilter = state.openLogErrorFilter.has(s.id);
  const logEntries = (state.logsByStream.get(s.id) || [])
    .map((l) => {
      const t = l.type || 'info';
      const hideStyle = errFilter && t === 'info' ? ' style="display:none;"' : '';
      return `<div class="log-entry log-${esc(t)}"${hideStyle}>${l.time ? `[${esc(l.time)}] ` : ''}${esc(l.message)}</div>`;
    })
    .join('');

  const routePort = s.listenPort ?? s.seiPort ?? null;
  const routeBadgeHtml = formatRoutePillHtml(s.effectiveRoute, s.requestedRoute, routePort);
  const extraRoutesHtml = Array.isArray(s.extraRoutes) && s.extraRoutes.length > 0
    ? s.extraRoutes.map((er) => {
      const lbl = `${er.accountName || er.accountId || 'Extra'} (${er.platform || 'rtmp'})`;
      if (er.error) {
        return `<span class="route-pill route-pill-err" title="${esc(er.error)}">+ ${esc(lbl)}: Error</span>`;
      }
      const isVpn = er.effectiveRoute === 'p9x-vpn';
      const pTxt = isVpn && (er.listenPort || er.proxyPort) ? ` :${esc(er.listenPort || er.proxyPort)}` : '';
      return `<span class="route-pill ${isVpn ? 'route-pill-vpn' : 'route-pill-direct'}">+ ${esc(lbl)} · ${isVpn ? `p9x-vpn${pTxt}` : 'directo'}</span>`;
    }).join(' ')
    : '';

  return `
    <div class="stream-card ${active ? 'is-running' : ''}" data-stream-id="${esc(s.id)}">
      <div class="stream-card-head">
        <div class="stream-title-group">
          <span class="slot-id">#${esc(s.id)}</span>
          <strong>${esc(cfg.accountName || cfg.accountId || 'Stream')}</strong>
          <span class="tag">${esc(platName)} • ${esc(cfg.quality || '1080p30')}</span>
          ${routeBadgeHtml}
        </div>
        <div class="stream-card-controls">
          <span class="badge ${badge.cls}" data-role="badge"><span class="dot"></span>${esc(badge.label)}</span>
          ${active ? `<button type="button" class="btn btn-sm btn-danger-sm btn-stop-stream" data-id="${esc(s.id)}" ${s.status === 'stopping' ? 'disabled' : ''}>${uiIcon('stop')} ${s.status === 'stopping' ? 'Deteniendo…' : 'Detener directo'}</button>` : ''}
        </div>
      </div>

      <div class="stream-meta">
        ${cfg.platform === 'tiktok' && cfg.tiktokTitle ? `<span>Título TikTok: <strong>${esc(cfg.tiktokTitle)}</strong></span>` : ''}
        ${cfg.platform === 'tiktok' ? `<span>Categoría: <strong>${esc((state.tiktokTopics || []).find((t) => String(t.id ?? t.value) === String(cfg.topicId || '5'))?.name || cfg.topicId || 'Gaming')}</strong></span>` : ''}
        <span>Modo: <strong>${esc(cfg.mode || '-')}</strong> (${esc(stats.encoder || cfg.encoder || 'auto')})</span>
        ${isDance ? `<span>Show 3D: <strong>${esc(cfg.danceParty?.style || 'arena_royale')}</strong> · Meta: <strong>${esc(cfg.danceParty?.goalCoins || 500)}</strong> · Pista: <strong>${esc(cfg.danceParty?.musicTrack || 'default_club_128bpm.wav')}</strong> (${esc((cfg.danceParty?.lang || 'en').toUpperCase())})</span>` : ''}
        ${cfg.antiRestriction ? '<span>🛡️ <strong>Escudo Anti-Restricción</strong></span>' : ''}
        ${routePort ? `<span>Proxy RTMP: <code>:${esc(routePort)}</code></span>` : ''}
        ${s.tiktokSession?.authMode ? `<span>Auth: <strong>${esc(s.tiktokSession.authMode)}</strong></span>` : ''}
        ${extraRoutesHtml ? `<span>Simulcast: ${extraRoutesHtml}</span>` : ''}
        ${liveGoalBadge}
        <span>${esc(alertsBadge)}</span>
        ${cfg.sourceUrl ? `<span>Origen: <a href="${esc(cfg.sourceUrl)}" target="_blank" rel="noopener">${esc(cfg.sourceUrl)}</a></span>` : ''}
        ${roomLink}
      </div>

      ${s.lastError && ['error', 'reconnecting'].includes(s.status) ? `
        <div class="stream-error-callout">${esc(s.lastError)}</div>
      ` : ''}

      <div class="mini-metrics">
        <div class="mini-metric">
          <span class="lbl">FPS</span>
          <span class="val" data-metric="fps">${esc(stats.fps ?? '0')}</span>
        </div>
        <div class="mini-metric">
          <span class="lbl">Bitrate</span>
          <span class="val" data-metric="bitrate">${esc(formatBitrateDisplay(stats.bitrate))}</span>
        </div>
        <div class="mini-metric">
          <span class="lbl">Velocidad</span>
          <span class="val" data-metric="speed">${esc(stats.speed ?? '0x')}</span>
        </div>
        <div class="mini-metric">
          <span class="lbl">Duración</span>
          <span class="val" data-metric="uptime">${esc(formatUptime(stats.uptimeSeconds || 0))}</span>
        </div>
      </div>

      ${(s.monetization || cfg.platform === 'tiktok' || isDance) ? (() => {
        const mon = s.monetization || {};
        const topW = Array.isArray(mon.topGifters) && mon.topGifters.length > 0
          ? `@${mon.topGifters[0].user} (${mon.topGifters[0].coins})`
          : '--';
        return `
          <div class="monetization-strip">
            <span>Monedas: <strong data-mon="coins">${esc(mon.totalCoins || 0)}</strong></span>
            <span>USD Est.: <strong data-mon="usd">$${Number(mon.estimatedUsd || 0).toFixed(2)}</strong></span>
            <span>Likes: <strong data-mon="likes">${esc(mon.totalLikes || 0)}</strong></span>
            <span>Follows: <strong data-mon="follows">${esc(mon.totalFollows || 0)}</strong></span>
            <span>Top Whale: <strong data-mon="top">${esc(topW)}</strong></span>
          </div>
        `;
      })() : ''}

      ${canLiveDonation ? `
        <div class="live-donation-bar">
          <input type="text" class="don-live-input" data-id="${esc(s.id)}" value="${esc(don.text || '')}" placeholder="${isDance ? 'Texto CTA inferior en vivo...' : 'Texto de donación (usa | para rotar mensajes)...'}" />
          <button type="button" class="btn btn-sm btn-accent-sm btn-save-don" data-id="${esc(s.id)}">${isDance ? 'Actualizar CTA' : 'Actualizar'}</button>
          ${!isDance ? `<button type="button" class="btn btn-sm btn-neutral-sm btn-toggle-don" data-id="${esc(s.id)}">${don.enabled ? `${uiIcon('pause')} Pausar Banner` : `${uiIcon('play')} Reanudar Banner`}</button>` : ''}
        </div>
      ` : ''}

      ${isTikTokCookiesStream && s.status === 'running' ? `
        <div class="live-donation-bar" style="margin-top:6px;">
          <input type="text" class="lg-live-desc-input" data-id="${esc(s.id)}" maxlength="80" value="${esc(lgCfg?.description || '')}" placeholder="Texto del widget nativo TikTok LIVE Goal..." />
          <button type="button" class="btn btn-sm btn-primary btn-apply-live-goal" data-id="${esc(s.id)}">🎯 Fijar LIVE Goal</button>
          ${(s.tiktokSession?.liveGoalOk || lgCfg?.enabled) ? `<button type="button" class="btn btn-sm btn-neutral-sm btn-cancel-live-goal" data-id="${esc(s.id)}">Ocultar Goal</button>` : ''}
        </div>
      ` : ''}

      ${isDance && s.status === 'running' ? (() => {
        const curStyle = cfg.danceParty?.style || 'faction_war';
        const curHud = cfg.danceParty?.giftHudMode === 'hidden' ? 'hidden' : 'floating';
        const curPos = cfg.danceParty?.giftHudPos || 'bottom_right';
        const curA = cfg.danceParty?.teamA || '';
        const curB = cfg.danceParty?.teamB || '';
        return `
          <div class="dp-style-bar">
            <span class="dp-test-label">Cambiar Guerra 3D en vivo:</span>
            <button type="button" class="btn btn-sm ${curStyle === 'faction_war' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-style" data-id="${esc(s.id)}" data-dp-style="faction_war">Guerra Bases</button>
            <button type="button" class="btn btn-sm ${curStyle === 'arena_royale' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-style" data-id="${esc(s.id)}" data-dp-style="arena_royale">Tanques PvP</button>
            <button type="button" class="btn btn-sm ${curStyle === 'king_duel' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-style" data-id="${esc(s.id)}" data-dp-style="king_duel">Fortaleza Rey</button>
            <button type="button" class="btn btn-sm ${curStyle === 'spinner_clash' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-style" data-id="${esc(s.id)}" data-dp-style="spinner_clash">Trompos 3D</button>
            <button type="button" class="btn btn-sm ${curStyle === 'club_plaza' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-style" data-id="${esc(s.id)}" data-dp-style="club_plaza">Club VIP</button>
            <button type="button" class="btn btn-sm ${curStyle === 'goku_live' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-style" data-id="${esc(s.id)}" data-dp-style="goku_live">Goku IA</button>
            <button type="button" class="btn btn-sm ${curStyle === 'vtuber_flow' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-style" data-id="${esc(s.id)}" data-dp-style="vtuber_flow">VTuber IA</button>
          </div>
          <div class="dp-style-bar" style="margin-top: 6px;">
            <span class="dp-test-label">Ventanita en vivo:</span>
            <button type="button" class="btn btn-sm ${curHud === 'floating' && curPos === 'bottom_right' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-hud" data-id="${esc(s.id)}" data-dp-hud="floating" data-dp-pos="bottom_right">Abj. Der</button>
            <button type="button" class="btn btn-sm ${curHud === 'floating' && curPos === 'bottom_left' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-hud" data-id="${esc(s.id)}" data-dp-hud="floating" data-dp-pos="bottom_left">Abj. Izq</button>
            <button type="button" class="btn btn-sm ${curHud === 'floating' && curPos === 'top_left' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-hud" data-id="${esc(s.id)}" data-dp-hud="floating" data-dp-pos="top_left">Arr. Izq</button>
            <button type="button" class="btn btn-sm ${curHud === 'floating' && curPos === 'top_right' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-hud" data-id="${esc(s.id)}" data-dp-hud="floating" data-dp-pos="top_right">Arr. Der</button>
            <button type="button" class="btn btn-sm ${curHud === 'hidden' ? 'btn-primary' : 'btn-neutral-sm'} btn-dp-hud" data-id="${esc(s.id)}" data-dp-hud="hidden" data-dp-pos="bottom_right">Ocultar (Solo Nativo)</button>
          </div>
          ${curStyle === 'faction_war' ? `
          <div class="live-donation-bar" style="margin-top: 6px;">
            <input type="text" class="dp-live-team-a" data-id="${esc(s.id)}" maxlength="12" value="${esc(curA)}" placeholder="Facción Roja (ROJO)" style="max-width: 140px;" />
            <span style="font-weight: 800; opacity: 0.8;">VS</span>
            <input type="text" class="dp-live-team-b" data-id="${esc(s.id)}" maxlength="12" value="${esc(curB)}" placeholder="Facción Azul (AZUL)" style="max-width: 140px;" />
            <button type="button" class="btn btn-sm btn-accent-sm btn-dp-teams" data-id="${esc(s.id)}">Aplicar VS</button>
          </div>
          ` : ''}
          ${curStyle === 'vtuber_flow' ? `
          <div class="dp-test-bar">
            <span class="dp-test-label">Probar VTuber IA en vivo:</span>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="member">+ Entra Usuario (Wave)</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="chat" data-dp-text="Hola! Como estas hoy?">+ Chat (Talk)</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="follow">+ Follow (Happy)</button>
            <button type="button" class="btn btn-sm btn-accent-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="20" data-dp-gift="Headphone TikTok">+ Regalo (Hype)</button>
          </div>
          ` : (curStyle === 'goku_live' ? `
          <div class="dp-test-bar">
            <span class="dp-test-label">Probar Goku en vivo:</span>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="member">+ Entra Usuario</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="chat" data-dp-text="Hola Goku! Como estas?">+ Chat</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="follow">+ Follow</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="like" data-dp-count="15">+15 Likes</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="5" data-dp-gift="Finger Heart">SSJ (5)</button>
            <button type="button" class="btn btn-sm btn-accent-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="20" data-dp-gift="Headphone TikTok">Kamehameha (20)</button>
            <button type="button" class="btn btn-sm btn-accent-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="30" data-dp-gift="Doughnut">SSJ Blue (30)</button>
            <button type="button" class="btn btn-sm btn-danger-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="100" data-dp-gift="Hand Hearts">Genkidama (100)</button>
          </div>
          ` : `
          <div class="dp-test-bar">
            <span class="dp-test-label">Probar ataque 3D:</span>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="chat" data-dp-text="${esc(curA || 'ROJO')}">+ Tropa ${esc(curA || 'Roja')}</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="chat" data-dp-text="${esc(curB || 'AZUL')}">+ Tropa ${esc(curB || 'Azul')}</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="follow">+ Follow</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="like" data-dp-count="10">+10 Likes</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="1" data-dp-gift="Rose">Tanques (1)</button>
            <button type="button" class="btn btn-sm btn-neutral-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="5" data-dp-gift="Finger Heart">Heli (5)</button>
            <button type="button" class="btn btn-sm btn-accent-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="20" data-dp-gift="Headphone TikTok">Misiles (20)</button>
            <button type="button" class="btn btn-sm btn-accent-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="30" data-dp-gift="Doughnut">Titán 2X (30)</button>
            <button type="button" class="btn btn-sm btn-danger-sm btn-dp-test" data-id="${esc(s.id)}" data-dp-type="gift" data-dp-coins="100" data-dp-gift="Hand Hearts">Nuke (100)</button>
          </div>
          `)}
        `;
      })() : ''}

      <div class="stream-actions">
        ${!active
          ? `
            ${canRelaunch && cfg.accountId && (isDance || cfg.sourceUrl)
              ? `<button type="button" class="btn btn-sm btn-accent-sm btn-relaunch-stream" data-id="${esc(s.id)}">${uiIcon('refresh')} Relanzar</button>`
              : ''}
            <button type="button" class="btn btn-sm btn-danger-sm btn-remove-stream" data-id="${esc(s.id)}">${uiIcon('trash')} Quitar</button>
          `
          : ''
        }
        ${cfg.sourceUrl || cfg.accountId || isDance
          ? `<button type="button" class="btn btn-sm btn-neutral-sm btn-clone-stream" data-id="${esc(s.id)}" title="Copiar ajustes al formulario superior">${uiIcon('copy')} Cargar</button>`
          : ''}
        <button type="button" class="btn btn-sm btn-neutral-sm btn-toggle-logs" data-id="${esc(s.id)}">
          ${uiIcon('terminal')} ${isLogsOpen ? 'Ocultar Logs' : 'Ver Logs'}
        </button>
      </div>

      <div class="logs-toolbar" style="display:${isLogsOpen ? 'flex' : 'none'};">
        <label class="logs-filter-chk">
          <input type="checkbox" class="chk-log-errors" data-id="${esc(s.id)}" ${errFilter ? 'checked' : ''} />
          <span>Solo errores y avisos</span>
        </label>
        <button type="button" class="btn btn-sm btn-neutral-sm btn-copy-logs" data-id="${esc(s.id)}">${uiIcon('copy')} Copiar Logs</button>
      </div>
      <div class="logs-drawer ${isLogsOpen ? 'open' : ''}" id="logs-${esc(s.id)}">${logEntries}</div>
    </div>
  `;
}

function getFilteredStreamsForActivePlatform() {
  const plat = getActivePlatformFilter();
  const all = Array.from(state.streams.values());
  if (!plat) return all;
  const accMap = new Map(state.accounts.map((a) => [a.id, a]));
  return all.filter((s) => (s.platform || accMap.get(s.config?.accountId)?.platform || s.account?.platform) === plat);
}

function updateStopAllButton() {
  if (!dom.stopAllStreamsBtn) return;
  const activeCount = getFilteredStreamsForActivePlatform().filter((s) =>
    ['running', 'starting', 'checking', 'reconnecting'].includes(s.status)
  ).length;
  dom.stopAllStreamsBtn.style.display = activeCount >= 2 ? 'inline-flex' : 'none';
}

function renderStreams() {
  updateStopAllButton();
  renderAlertStreamTargets();
  window.Projecto9xPro?.syncTtsLiveAvailability?.();
  const plat = getActivePlatformFilter();
  const list = getFilteredStreamsForActivePlatform();
  if (list.length === 0) {
    const platLabel = plat ? getPlatformDisplayName(plat) : 'Projecto 9x';
    const isDance = dom.modeSelect?.value === 'dance_party';
    const emptyPrompt = isDance
      ? 'Elige una escena y abre la vista previa.'
      : 'Pega el enlace de origen.';
    dom.streamsContainer.innerHTML = `
      <div class="empty-state" data-empty-source="${isDance ? 'dance_party' : 'restream'}">
        No hay transmisiones activas en ${esc(platLabel)}. ${emptyPrompt}
      </div>
    `;
    return;
  }

  // Preservar foco y borradores sin guardar en .don-live-input / .lg-live-desc-input durante eventos stream_status SSE
  const activeEl = document.activeElement;
  const focusedCls = activeEl?.classList?.contains('don-live-input')
    ? 'don-live-input'
    : (activeEl?.classList?.contains('lg-live-desc-input') ? 'lg-live-desc-input' : null);
  const focusedSid = focusedCls ? activeEl.dataset.id : null;
  const selStart = focusedSid ? activeEl.selectionStart : null;
  const selEnd = focusedSid ? activeEl.selectionEnd : null;
  const drafts = new Map();
  for (const inp of dom.streamsContainer.querySelectorAll('.don-live-input, .lg-live-desc-input')) {
    const cls = inp.classList.contains('lg-live-desc-input') ? 'lg-live-desc-input' : 'don-live-input';
    if (inp.value !== inp.defaultValue || (inp.dataset.id === focusedSid && cls === focusedCls)) {
      drafts.set(`${cls}:${inp.dataset.id}`, inp.value);
    }
  }

  dom.streamsContainer.innerHTML = list.map(buildStreamCardHtml).join('');

  for (const [key, draftVal] of drafts.entries()) {
    const idx = key.indexOf(':');
    const cls = key.slice(0, idx);
    const sid = key.slice(idx + 1);
    const newInp = dom.streamsContainer.querySelector(`.${cls}[data-id="${CSS.escape(sid)}"]`);
    if (newInp) newInp.value = draftVal;
  }
  if (focusedSid && focusedCls) {
    const newFocus = dom.streamsContainer.querySelector(`.${focusedCls}[data-id="${CSS.escape(focusedSid)}"]`);
    if (newFocus) {
      newFocus.focus();
      if (typeof selStart === 'number' && typeof selEnd === 'number') {
        try { newFocus.setSelectionRange(selStart, selEnd); } catch {}
      }
    }
  }

  for (const sid of state.openLogs) {
    const drawer = document.getElementById(`logs-${sid}`);
    if (drawer) drawer.scrollTop = drawer.scrollHeight;
  }
}

function updateStreamStatsInPlace(streamId, stats, monetization = null) {
  const existing = state.streams.get(streamId);
  if (existing) {
    existing.stats = { ...(existing.stats || {}), ...stats };
    if (monetization) existing.monetization = monetization;
  }

  const card = dom.streamsContainer.querySelector(`.stream-card[data-stream-id="${CSS.escape(streamId)}"]`);
  if (!card) return;

  const setVal = (key, text) => {
    const el = card.querySelector(`[data-metric="${key}"]`);
    if (el) el.textContent = text;
  };
  setVal('fps', stats.fps ?? '0');
  setVal('bitrate', formatBitrateDisplay(stats.bitrate));
  setVal('speed', stats.speed ?? '0x');
  setVal('uptime', formatUptime(stats.uptimeSeconds || 0));

  if (monetization) {
    const setMon = (key, text) => {
      const el = card.querySelector(`[data-mon="${key}"]`);
      if (el) el.textContent = text;
    };
    setMon('coins', monetization.totalCoins || 0);
    setMon('usd', `$${Number(monetization.estimatedUsd || 0).toFixed(2)}`);
    setMon('likes', monetization.totalLikes || 0);
    setMon('follows', monetization.totalFollows || 0);
    const topW = Array.isArray(monetization.topGifters) && monetization.topGifters.length > 0
      ? `@${monetization.topGifters[0].user} (${monetization.topGifters[0].coins})`
      : '--';
    setMon('top', topW);
  }
}

function normalizeStreamLog(value) {
  if (typeof value === 'string') value = { line: value };
  const message = value?.message ?? value?.line ?? '';
  const type = value?.type ?? (/\b(error|failed|falló)\b/i.test(message) ? 'error' : 'info');
  const time = value?.time ?? (value?.ts ? new Date(value.ts).toLocaleTimeString() : '');
  return { streamId: value?.streamId ?? value?.id, message, type, time };
}

function appendStreamLog(entry) {
  entry = normalizeStreamLog(entry);
  const sid = entry.streamId;
  if (!sid) return;
  let arr = state.logsByStream.get(sid);
  if (!arr) {
    arr = [];
    state.logsByStream.set(sid, arr);
  }
  arr.push(entry);
  if (arr.length > 150) arr.shift();

  const drawer = document.getElementById(`logs-${sid}`);
  if (drawer) {
    const div = document.createElement('div');
    const t = entry.type || 'info';
    div.className = `log-entry log-${t}`;
    div.textContent = `${entry.time ? `[${entry.time}] ` : ''}${entry.message}`;
    if (state.openLogErrorFilter.has(sid) && t === 'info') {
      div.style.display = 'none';
    }
    drawer.appendChild(div);
    while (drawer.children.length > 150) {
      drawer.removeChild(drawer.firstChild);
    }
    if (state.openLogs.has(sid)) {
      drawer.scrollTop = drawer.scrollHeight;
    }
  }
}

async function handleLaunchStream() {
  const accountId = dom.accountSelect.value;
  const mode = dom.modeSelect.value;
  const isDance = mode === 'dance_party';
  const sourceUrl = isDance ? '' : dom.sourceUrl.value.trim();

  if (!accountId) {
    notify('Primero configura o selecciona una cuenta destino.', true);
    return;
  }
  const selectedAcc = state.accounts.find((a) => a.id === accountId);
  if (selectedAcc && selectedAcc.platform === 'facebook' && !selectedAcc.hasStreamKey) {
    const msg = `La página "${selectedAcc.name}" no tiene Stream Key RTMPS configurada para Facebook Live. Agrégala en Cuentas Facebook → Configurar Live antes de iniciar.`;
    renderStreamLaunchError(msg);
    notify(msg, true);
    return;
  }
  if (!isDance && !sourceUrl) {
    notify('Pega el enlace de origen del directo.', true);
    return;
  }

  dom.launchStreamBtn.disabled = true;
  dom.launchStreamBtn.textContent = 'Iniciando transmisión...';
  renderStreamLaunchError(null);

  try {
    const useVpnOverride = parseUseVpnValue(dom.streamUseVpn?.value);
    const payload = {
      accountId,
      ...(useVpnOverride !== null ? { useVpn: useVpnOverride } : {}),
      sourceUrl,
      mode,
      quality: dom.qualitySelect.value,
      encoder: dom.encoderSelect?.value || 'auto',
      tiktokTitle: dom.tiktokTitle.value.trim(),
      topicId: dom.tiktokTopic?.value || '5',
      alertsTarget: dom.streamAlertsTarget?.value.trim() || '',
      alerts: {
        enabled: dom.streamAlertsEnabled ? dom.streamAlertsEnabled.checked : true
      },
      autoReconnect: dom.autoReconnect.checked,
      reconnectDelay: Number(dom.reconnectDelay.value) || 5,
      antiRestriction: dom.antiRestrictionChk ? dom.antiRestrictionChk.checked : true,
      extraAccountIds: (window.Projecto9xPro?.getSelectedSimulcastIds?.() || []).filter((id) => id && id !== accountId),
      ...(isDance ? {
        danceParty: {
          style: dom.dpStyleSelect?.value || 'faction_war',
          goalCoins: Math.max(100, Number(dom.dpGoalCoins?.value) || 500),
          lang: dom.dpLangSelect?.value === 'es' ? 'es' : 'en',
          teamA: dom.dpTeamA?.value.trim().slice(0, 12) || '',
          teamB: dom.dpTeamB?.value.trim().slice(0, 12) || '',
          giftHudMode: dom.dpGiftHudSelect?.value === 'hidden' ? 'hidden' : 'floating',
          giftHudPos: dom.dpGiftHudPos?.value || 'bottom_right',
          giftHudTitle: dom.dpGiftHudTitle?.value.trim().slice(0, 24) || '',
          giftLabels: getGiftLabelsFromForm(),
          sfxEnabled: dom.dpSfxEnabled ? dom.dpSfxEnabled.checked : true,
          nativeGiftGoal: dom.dpNativeGiftGoal ? dom.dpNativeGiftGoal.checked : true,
          nativeGoalDesc: dom.dpNativeGoalDesc?.value.trim().slice(0, 80) || '',
          nativeGoalTargets: getNativeGoalTargetsFromForm(),
          musicTrack: dom.dpMusicSelect?.value || '',
          ambientBots: dom.dpAmbientBots ? dom.dpAmbientBots.checked : true,
          vtuberProfile: window.Projecto9xVtuber?.getSelectedProfileId?.() || 'default'
        },
        liveGoal: {
          enabled: dom.dpNativeGiftGoal ? dom.dpNativeGiftGoal.checked : true,
          description: dom.dpNativeGoalDesc?.value.trim().slice(0, 80) || '',
          targets: getNativeGoalTargetsFromForm()
        }
      } : {
        liveGoal: {
          enabled: dom.rsNativeGiftGoal ? dom.rsNativeGiftGoal.checked : false,
          description: dom.rsNativeGoalDesc?.value.trim().slice(0, 80) || '',
          targets: {
            rose: Math.max(1, Math.min(9999, Math.round(Number(dom.rsGoalTarget_rose?.value) || 50))),
            finger_heart: Math.max(1, Math.min(9999, Math.round(Number(dom.rsGoalTarget_finger_heart?.value) || 15))),
            doughnut: Math.max(1, Math.min(9999, Math.round(Number(dom.rsGoalTarget_doughnut?.value) || 5)))
          }
        }
      }),
      donation: {
        enabled: isDance ? false : dom.donEnabled.checked,
        text: dom.donText.value.trim(),
        position: dom.donPosition.value,
        style: dom.donStyle?.value || 'dark',
        displayMode: dom.donDisplayMode.value,
        rotateSec: Number(dom.donRotateSec?.value) || 25,
        intervalSec: Number(dom.donInterval.value) || 180,
        durationSec: Number(dom.donDuration.value) || 25
      }
    };

    const data = await apiJson('/api/streams', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });

    if (data.stream) {
      trackDonationCapability(data.stream);
      storeStreamSnapshot(data.stream);
      state.openLogs.add(data.stream.id);
      renderStreams();
    }
    if (!isDance) dom.sourceUrl.value = '';
    renderStreamLaunchError(null);
    const routeTxt = data.stream?.effectiveRoute ? ` [${data.stream.effectiveRoute}]` : '';
    notify(`Slot #${data.stream?.id || ''} iniciado${routeTxt}.`);
  } catch (err) {
    renderStreamLaunchError(err);
    notify(err.message, true);
  } finally {
    dom.launchStreamBtn.disabled = false;
    dom.launchStreamBtn.innerHTML = `${uiIcon('play')} <span>Iniciar Transmisión</span>`;
  }
}

async function handleRelaunchStream(id, btn) {
  const s = state.streams.get(id);
  const cfg = s?.config;
  const isDance = cfg?.mode === 'dance_party';
  if (!cfg || !cfg.accountId || (!isDance && !cfg.sourceUrl)) {
    notify('No hay configuración suficiente para relanzar este slot.', true);
    return;
  }

  btn.disabled = true;
  btn.textContent = 'Relanzando...';
  renderStreamLaunchError(null);

  try {
    const useVpnVal = parseUseVpnValue(cfg.useVpn ?? cfg.use_vpn);
    const payload = {
      accountId: cfg.accountId,
      ...(useVpnVal !== null ? { useVpn: useVpnVal } : {}),
      extraAccountIds: Array.isArray(cfg.extraAccountIds) ? cfg.extraAccountIds : [],
      sourceUrl: isDance ? '' : cfg.sourceUrl,
      mode: cfg.mode || 'vertical_blur',
      quality: cfg.quality || '720p30',
      encoder: cfg.encoder || 'auto',
      tiktokTitle: cfg.tiktokTitle || '',
      topicId: cfg.topicId || '5',
      alertsTarget: cfg.alertsTarget || '',
      alerts: cfg.alerts ? { ...cfg.alerts } : { enabled: true },
      autoReconnect: cfg.autoReconnect !== false,
      reconnectDelay: Number(cfg.reconnectDelay) || 5,
      antiRestriction: Boolean(cfg.antiRestriction),
      ...(cfg.danceParty ? { danceParty: { ...cfg.danceParty } } : {}),
      ...(cfg.liveGoal ? { liveGoal: { ...cfg.liveGoal } } : {}),
      donation: cfg.donation ? { ...cfg.donation } : { enabled: false }
    };

    const data = await apiJson('/api/streams', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });

    if (data.stream) {
      trackDonationCapability(data.stream);
      storeStreamSnapshot(data.stream);
      state.openLogs.add(data.stream.id);
      renderStreams();
    }
    notify(`Relanzado en nuevo slot #${data.stream?.id || ''}.`);
  } catch (err) {
    renderStreamLaunchError(err);
    notify(err.message, true);
    btn.disabled = false;
    btn.innerHTML = `${uiIcon('refresh')} Relanzar`;
  }
}

async function handleStopStream(id, btn) {
  btn.disabled = true;
  btn.textContent = 'Deteniendo...';
  try {
    const result = await apiJson(`/api/streams/${encodeURIComponent(id)}/stop`, { method: 'POST' });
    if (result.stream) {
      storeStreamSnapshot(result.stream);
      renderStreams();
    }
    notify(`Transmisión #${id} detenida.`);
  } catch (err) {
    notify(err.message, true);
    btn.disabled = false;
    btn.innerHTML = `${uiIcon('stop')} Detener directo`;
  }
}

async function handleRemoveStream(id) {
  try {
    await apiJson(`/api/streams/${encodeURIComponent(id)}`, { method: 'DELETE' });
    state.streams.delete(id);
    state.logsByStream.delete(id);
    state.openLogs.delete(id);
    state.openLogErrorFilter.delete(id);
    state.donationCapableStreams.delete(id);
    renderStreams();
  } catch (err) {
    notify(err.message, true);
  }
}

async function handleStopAllStreams() {
  const activeIds = Array.from(state.streams.values())
    .filter((s) => ['running', 'starting', 'checking', 'reconnecting'].includes(s.status))
    .map((s) => s.id);
  if (activeIds.length === 0) return;
  if (!confirm(`¿Detener las ${activeIds.length} transmisiones activas?`)) return;

  if (dom.stopAllStreamsBtn) {
    dom.stopAllStreamsBtn.disabled = true;
    dom.stopAllStreamsBtn.textContent = 'Deteniendo...';
  }
  try {
    await Promise.allSettled(
      activeIds.map((id) => apiJson(`/api/streams/${encodeURIComponent(id)}/stop`, { method: 'POST' }))
    );
    notify(`Se enviaron señales de parada a ${activeIds.length} streams.`);
  } finally {
    if (dom.stopAllStreamsBtn) {
      dom.stopAllStreamsBtn.disabled = false;
      dom.stopAllStreamsBtn.innerHTML = `${uiIcon('stop')} <span>Detener Todos</span>`;
    }
    updateStopAllButton();
  }
}

function handleCloneStreamToForm(id) {
  const s = state.streams.get(id);
  const cfg = s?.config;
  if (!cfg) return;

  if (cfg.accountId && state.accounts.some((a) => a.id === cfg.accountId) && dom.accountSelect) {
    dom.accountSelect.value = cfg.accountId;
    syncSelectedAccountUI();
  }
  if (dom.sourceUrl) dom.sourceUrl.value = cfg.sourceUrl || '';
  if (dom.tiktokTitle) dom.tiktokTitle.value = cfg.tiktokTitle || '';
  if (cfg.topicId && dom.tiktokTopic) dom.tiktokTopic.value = String(cfg.topicId);
  if (cfg.mode && dom.modeSelect) dom.modeSelect.value = cfg.mode;
  if (cfg.quality && dom.qualitySelect) dom.qualitySelect.value = cfg.quality;
  if (cfg.encoder && dom.encoderSelect) dom.encoderSelect.value = cfg.encoder;
  if (dom.streamUseVpn) {
    dom.streamUseVpn.value = formatUseVpnValue(cfg.useVpn ?? cfg.use_vpn);
    updateStreamRouteHint();
  }
  if (Array.isArray(cfg.extraAccountIds)) {
    window.Projecto9xPro?.setSelectedSimulcastIds?.(cfg.extraAccountIds);
  }
  if (dom.streamAlertsEnabled) dom.streamAlertsEnabled.checked = cfg.alerts?.enabled !== false;
  if (dom.streamAlertsTarget) dom.streamAlertsTarget.value = cfg.alertsTarget || '';
  if (dom.autoReconnect) dom.autoReconnect.checked = cfg.autoReconnect !== false;
  if (cfg.reconnectDelay && dom.reconnectDelay) dom.reconnectDelay.value = cfg.reconnectDelay;
  if (dom.antiRestrictionChk) dom.antiRestrictionChk.checked = Boolean(cfg.antiRestriction);

  const don = cfg.donation || {};
  if (dom.donEnabled && don.enabled !== undefined) dom.donEnabled.checked = Boolean(don.enabled);
  if (dom.donText && don.text !== undefined) dom.donText.value = don.text;
  if (dom.donPosition && don.position) dom.donPosition.value = don.position;
  if (dom.donStyle && don.style) dom.donStyle.value = don.style;
  if (dom.donDisplayMode && don.displayMode) dom.donDisplayMode.value = don.displayMode;
  if (dom.donRotateSec && don.rotateSec) dom.donRotateSec.value = don.rotateSec;
  if (dom.donInterval && don.intervalSec) dom.donInterval.value = don.intervalSec;
  if (dom.donDuration && don.durationSec) dom.donDuration.value = don.durationSec;

  const dp = cfg.danceParty || {};
  if (dom.dpStyleSelect && dp.style) dom.dpStyleSelect.value = dp.style;
  if (dom.dpGoalCoins && dp.goalCoins) dom.dpGoalCoins.value = dp.goalCoins;
  if (dom.dpLangSelect && dp.lang) dom.dpLangSelect.value = dp.lang;
  if (dom.dpGiftHudSelect && dp.giftHudMode) dom.dpGiftHudSelect.value = dp.giftHudMode;
  if (dom.dpGiftHudPos && dp.giftHudPos) dom.dpGiftHudPos.value = dp.giftHudPos;
  if (dom.dpGiftHudTitle) dom.dpGiftHudTitle.value = dp.giftHudTitle || '';
  setGiftLabelsToForm(dp.giftLabels);
  if (dom.dpTeamA) dom.dpTeamA.value = dp.teamA || '';
  if (dom.dpTeamB) dom.dpTeamB.value = dp.teamB || '';
  if (dp.musicTrack) renderDanceMusicSelect(dp.musicTrack);
  if (dom.dpAmbientBots && typeof dp.ambientBots === 'boolean') dom.dpAmbientBots.checked = dp.ambientBots;
  if (dom.dpSfxEnabled && typeof dp.sfxEnabled === 'boolean') dom.dpSfxEnabled.checked = dp.sfxEnabled;
  if (dom.dpNativeGiftGoal && typeof dp.nativeGiftGoal === 'boolean') dom.dpNativeGiftGoal.checked = dp.nativeGiftGoal;
  if (dom.dpNativeGoalDesc) dom.dpNativeGoalDesc.value = dp.nativeGoalDesc || '';
  if (dp.nativeGoalTargets) {
    if (dom.dpGoalTarget_rose && dp.nativeGoalTargets.rose) dom.dpGoalTarget_rose.value = dp.nativeGoalTargets.rose;
    if (dom.dpGoalTarget_finger_heart && dp.nativeGoalTargets.finger_heart) dom.dpGoalTarget_finger_heart.value = dp.nativeGoalTargets.finger_heart;
    if (dom.dpGoalTarget_doughnut && dp.nativeGoalTargets.doughnut) dom.dpGoalTarget_doughnut.value = dp.nativeGoalTargets.doughnut;
  }
  const lg = cfg.liveGoal || {};
  if (dom.rsNativeGiftGoal && typeof lg.enabled === 'boolean') dom.rsNativeGiftGoal.checked = lg.enabled;
  if (dom.rsNativeGoalDesc && lg.description !== undefined) dom.rsNativeGoalDesc.value = lg.description || '';
  if (lg.targets) {
    if (dom.rsGoalTarget_rose && lg.targets.rose) dom.rsGoalTarget_rose.value = lg.targets.rose;
    if (dom.rsGoalTarget_finger_heart && lg.targets.finger_heart) dom.rsGoalTarget_finger_heart.value = lg.targets.finger_heart;
    if (dom.rsGoalTarget_doughnut && lg.targets.doughnut) dom.rsGoalTarget_doughnut.value = lg.targets.doughnut;
  }
  syncWar3dVisualSelectors();
  checkLivePolicyGuard();

  syncDonationFormFields();
  if (cfg.mode !== 'dance_party') dom.sourceUrl?.focus();
  window.scrollTo({ top: 0, behavior: 'smooth' });
  notify(`Ajustes del slot #${id} cargados en el formulario.`);
}

async function handleCopyLogs(id) {
  let logs = state.logsByStream.get(id) || [];
  if (logs.length === 0) {
    try {
      const data = await apiJson(`/api/streams/${encodeURIComponent(id)}/logs`);
      if (Array.isArray(data.logs)) {
        logs = data.logs.map(normalizeStreamLog);
        state.logsByStream.set(id, logs);
      }
    } catch {}
  }
  const errOnly = state.openLogErrorFilter.has(id);
  const filtered = errOnly ? logs.filter((l) => (l.type || 'info') !== 'info') : logs;
  if (filtered.length === 0) {
    notify('No hay registros para copiar en este slot.', true);
    return;
  }
  const text = filtered.map((l) => `[${l.time}] [${(l.type || 'info').toUpperCase()}] ${l.message}`).join('\n');
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
    } else {
      const ta = document.createElement('textarea');
      ta.value = text;
      document.body.appendChild(ta);
      ta.select();
      document.execCommand('copy');
      ta.remove();
    }
    notify(`Logs de #${id} copiados (${filtered.length} líneas).`);
  } catch {
    notify('No se pudo copiar al portapapeles.', true);
  }
}

async function handleUpdateDonationText(id, btn) {
  const card = btn.closest('.stream-card');
  const input = card?.querySelector('.don-live-input');
  const text = input ? input.value.trim() : '';
  if (!text) {
    notify('Escribe un texto de donación válido.', true);
    return;
  }

  btn.disabled = true;
  try {
    const data = await apiJson(`/api/streams/${encodeURIComponent(id)}/donation`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ text })
    });
    if (data.stream) {
      storeStreamSnapshot(data.stream);
    } else {
      const st = state.streams.get(id);
      if (st) {
        st.config = st.config || {};
        st.config.donation = { ...(st.config.donation || {}), ...(data.donation || { text }) };
      }
    }
    renderStreams();
    notify('Texto de donación actualizado en vivo.');
  } catch (err) {
    notify(err.message, true);
  } finally {
    btn.disabled = false;
  }
}

async function handleToggleDonationBanner(id, btn) {
  const st = state.streams.get(id);
  const currentEnabled = Boolean(st?.config?.donation?.enabled ?? !st?.donationPaused);
  const nextEnabled = !currentEnabled;

  btn.disabled = true;
  try {
    const data = await apiJson(`/api/streams/${encodeURIComponent(id)}/donation`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ enabled: nextEnabled, paused: !nextEnabled })
    });
    if (data.stream) {
      storeStreamSnapshot(data.stream);
    } else if (st) {
      st.donationPaused = !nextEnabled;
      st.config = st.config || {};
      st.config.donation = { ...(st.config.donation || {}), ...(data.donation || { enabled: nextEnabled }) };
    }
    renderStreams();
    notify(nextEnabled ? 'Banner de donaciones reanudado en vivo.' : 'Banner de donaciones pausado en vivo.');
  } catch (err) {
    notify(err.message, true);
  } finally {
    btn.disabled = false;
  }
}

async function handleUpdateStreamLiveGoal(id, btn, enabled = true) {
  const card = btn.closest('.stream-card');
  const inp = card?.querySelector('.lg-live-desc-input');
  const description = inp ? inp.value.trim() : '';
  const origHtml = btn.innerHTML;
  btn.disabled = true;
  btn.textContent = enabled ? 'Fijando...' : 'Ocultando...';
  try {
    const data = await apiJson(`/api/streams/${encodeURIComponent(id)}/live-goal`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ enabled, ...(enabled ? { description } : {}) })
    });
    const st = state.streams.get(id);
    if (st) {
      st.config = st.config || {};
      if (data.liveGoal) st.config.liveGoal = data.liveGoal;
      if (data.tiktokSession) st.tiktokSession = data.tiktokSession;
    }
    renderStreams();
    notify(enabled ? '🎯 Widget nativo TikTok LIVE Goal actualizado y fijado en pantalla.' : 'Widget TikTok LIVE Goal ocultado en vivo.');
  } catch (err) {
    notify(err.message, true);
    btn.disabled = false;
    btn.innerHTML = origHtml;
  }
}

async function handleToggleLogs(id) {
  if (state.openLogs.has(id)) {
    state.openLogs.delete(id);
    renderStreams();
    return;
  }

  state.openLogs.add(id);
  if (!state.logsByStream.has(id) || state.logsByStream.get(id).length === 0) {
    try {
      const data = await apiJson(`/api/streams/${encodeURIComponent(id)}/logs`);
      if (Array.isArray(data.logs)) {
        state.logsByStream.set(id, data.logs.map(normalizeStreamLog));
      }
    } catch {}
  }
  renderStreams();
}

// --- Alertas GIF Configurables UI ---
function readFileAsDataURL(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ''));
    reader.onerror = () => reject(new Error('No se pudo leer el archivo seleccionado.'));
    reader.readAsDataURL(file);
  });
}

async function refreshAlertsState(forceForm = false) {
  const data = await apiJson('/api/alerts');
  if (data.config) state.alertsConfig = data.config;
  if (data.status) state.alertsStatus = data.status;
  if (Array.isArray(data.sounds)) state.alertSounds = data.sounds;
  if (data.overlayKey !== undefined) state.overlayKey = data.overlayKey;
  renderAlertsSection(forceForm);
  updateLayoutPreview();
  return data;
}

function renderAlertStreamTargets() {
  const streams = Array.from(state.streams.values());
  if (dom.alTestTarget) {
    const prev = dom.alTestTarget.value || 'all';
    const opts = [
      ['all', 'Todos (Panel + Overlay + Streams activos)'],
      ['preview', 'Solo Panel y /overlay']
    ];
    for (const s of streams) {
      const label = `#${s.id} • ${s.config?.accountName || s.config?.platform || 'Stream'} (${s.status})`;
      opts.push([s.id, label]);
    }
    dom.alTestTarget.innerHTML = opts.map(([v, l]) => `<option value="${esc(v)}">${esc(l)}</option>`).join('');
    dom.alTestTarget.value = opts.some(([v]) => v === prev) ? prev : 'all';
  }

  if (dom.alOverlayStreamSelect) {
    const prev = dom.alOverlayStreamSelect.value || 'all';
    const opts = [
      ['all', 'Todos los streams + preview'],
      ['preview', 'Solo pruebas (preview)']
    ];
    for (const s of streams) {
      opts.push([s.id, `#${s.id} (${s.config?.accountName || s.config?.platform || 'Stream'})`]);
    }
    dom.alOverlayStreamSelect.innerHTML = opts.map(([v, l]) => `<option value="${esc(v)}">${esc(l)}</option>`).join('');
    dom.alOverlayStreamSelect.value = opts.some(([v]) => v === prev) ? prev : 'all';
  }
}

function renderOverlayUrlAndPreview() {
  if (!dom.alOverlayUrlInput) return;
  const targetStream = dom.alOverlayStreamSelect?.value || 'all';
  const muteObs = Boolean(dom.alOverlayMuteChk?.checked);
  const path = targetStream === 'all' ? '/overlay' : `/overlay/${encodeURIComponent(targetStream)}`;

  const obsQs = new URLSearchParams();
  if (state.overlayKey) obsQs.set('key', state.overlayKey);
  if (muteObs) obsQs.set('mute', '1');
  const obsQsStr = obsQs.toString() ? `?${obsQs.toString()}` : '';
  const obsUrl = `${window.location.origin}${path}${obsQsStr}`;

  dom.alOverlayUrlInput.value = obsUrl;
  if (dom.alOpenOverlayLink) dom.alOpenOverlayLink.href = `${path}${obsQsStr}`;

  if (dom.alOverlayIframe) {
    const embedQs = new URLSearchParams({ embed: '1', bg: 'dark', mute: '1' });
    if (targetStream !== 'all') embedQs.set('stream', targetStream);
    if (state.overlayKey) embedQs.set('key', state.overlayKey);
    const embedUrl = `/overlay?${embedQs.toString()}`;
    if (dom.alOverlayIframe.dataset.loadedSrc !== embedUrl) {
      dom.alOverlayIframe.dataset.loadedSrc = embedUrl;
      dom.alOverlayIframe.src = embedUrl;
    }
  }
}

function renderAlertSoundControls() {
  if (!dom.alSoundSelect) return;
  const cfg = state.alertsConfig || {};
  const currentUrl = cfg.defaultSoundUrl || '';
  const sounds = Array.isArray(state.alertSounds) ? state.alertSounds : [];

  const opts = ['<option value="">Timbre sintetizado base</option>'];
  let matched = !currentUrl;
  for (const s of sounds) {
    const sel = s.url === currentUrl;
    if (sel) matched = true;
    opts.push(`<option value="${esc(s.url)}" ${sel ? 'selected' : ''}>${esc(s.filename)}</option>`);
  }
  if (currentUrl && !matched) {
    const fallbackName = decodeURIComponent(currentUrl.split('/').pop() || 'audio');
    opts.push(`<option value="${esc(currentUrl)}" selected>${esc(fallbackName)}</option>`);
  }
  dom.alSoundSelect.innerHTML = opts.join('');
  dom.alSoundSelect.value = currentUrl;

  if (dom.alDeleteSoundBtn) {
    const canDel = sounds.some((s) => s.url === currentUrl);
    dom.alDeleteSoundBtn.disabled = !canDel;
  }
  if (dom.alResetSoundBtn) {
    dom.alResetSoundBtn.disabled = !currentUrl;
  }
}

function renderAlertsActiveStatus() {
  if (!dom.alActiveStatusBanner) return;
  const st = state.alertsStatus || {};
  const activeEntries = Object.entries(st.active || {});
  const queues = st.queuedCounts || {};
  const totalQueued = Object.values(queues).reduce((acc, n) => acc + (Number(n) || 0), 0);

  if (activeEntries.length === 0 && totalQueued === 0) {
    dom.alActiveStatusBanner.style.display = 'none';
    dom.alActiveStatusBanner.textContent = '';
    return;
  }

  const parts = [];
  if (activeEntries.length > 0) {
    const activeSummary = activeEntries
      .map(([k, a]) => `${k}: ${a.gif?.name || 'GIF'} (@${a.user || 'viewer'})`)
      .join(' | ');
    parts.push(`Reproduciendo: ${activeSummary}`);
  }
  if (totalQueued > 0) {
    parts.push(`En cola: ${totalQueued}`);
  }
  dom.alActiveStatusBanner.textContent = parts.join(' • ');
  dom.alActiveStatusBanner.style.display = 'flex';
}

function renderAlertsGifsAndSelects() {
  const cfg = state.alertsConfig || {};
  const gifs = Array.isArray(cfg.gifs) ? cfg.gifs : [];
  const enabledCount = gifs.filter((g) => g.enabled !== false).length;

  if (dom.alertsGifsCount) dom.alertsGifsCount.textContent = String(enabledCount);

  for (const [sel, placeholder] of [
    [dom.alRuleGifSelect, '-- Usar pool aleatorio --'],
    [dom.alTestGifId, 'Según reglas / pool automático']
  ]) {
    if (!sel) continue;
    const prev = sel.value;
    sel.innerHTML = '';
    if (placeholder) {
      const opt = document.createElement('option');
      opt.value = '';
      opt.textContent = placeholder;
      sel.appendChild(opt);
    }
    for (const g of gifs) {
      const opt = document.createElement('option');
      opt.value = g.id;
      opt.textContent = g.enabled === false ? `${g.name} (desactivado)` : g.name;
      sel.appendChild(opt);
    }
    if (prev && Array.from(sel.options).some((o) => o.value === prev)) {
      sel.value = prev;
    }
  }

  if (!dom.alGifsGrid) return;
  if (gifs.length === 0) {
    dom.alGifsGrid.innerHTML = '<div class="empty-state">Tu biblioteca de GIFs está vacía. Selecciona un GIF del buscador de arriba o sube un archivo local.</div>';
    return;
  }

  dom.alGifsGrid.innerHTML = gifs.map((g) => {
    const enabled = g.enabled !== false;
    return `
      <div class="al-gif-card ${enabled ? '' : 'is-disabled'}" data-gif-id="${esc(g.id)}">
        <img class="al-gif-thumb" src="${esc(g.url)}" alt="${esc(g.name)}" loading="lazy" />
        <div class="al-gif-title">${esc(g.name)}</div>
        <span class="tag">${g.builtin ? 'Base' : 'Subido'} • ${enabled ? 'En Pool' : 'Oculto'}</span>
        <div class="al-gif-actions">
          <button type="button" class="btn btn-sm btn-accent-sm btn-test-gif" data-id="${esc(g.id)}" title="Probar este GIF" aria-label="Probar GIF">${uiIcon('play')}</button>
          <button type="button" class="btn btn-sm btn-neutral-sm btn-rename-gif" data-id="${esc(g.id)}" title="Renombrar GIF" aria-label="Renombrar GIF">${uiIcon('edit')}</button>
          <button type="button" class="btn btn-sm btn-neutral-sm btn-toggle-gif" data-id="${esc(g.id)}" title="${enabled ? 'Pausar GIF' : 'Activar GIF'}" aria-label="Alternar GIF">${uiIcon(enabled ? 'pause' : 'check')}</button>
          ${!g.builtin ? `<button type="button" class="btn btn-sm btn-danger-sm btn-delete-gif" data-id="${esc(g.id)}" title="Eliminar GIF" aria-label="Eliminar GIF">${uiIcon('trash')}</button>` : ''}
        </div>
      </div>
    `;
  }).join('');
}

function renderAlertsRules() {
  if (!dom.alRulesList) return;
  const cfg = state.alertsConfig || {};
  const rules = Array.isArray(cfg.rules) ? cfg.rules : [];
  const gifById = new Map((cfg.gifs || []).map((g) => [g.id, g]));

  if (rules.length === 0) {
    dom.alRulesList.innerHTML = '<div class="empty-state">Sin reglas fijas: cualquier mensaje del chat usará el pool aleatorio.</div>';
    return;
  }

  const typeLabels = {
    contains: 'Contiene',
    command: 'Comando',
    startsWith: 'Empieza con',
    exact: 'Exacto',
    regex: 'Regex'
  };

  dom.alRulesList.innerHTML = rules.map((r) => {
    const gif = gifById.get(r.gifId);
    const enabled = r.enabled !== false;
    const isRandom = r.poolMode === 'random';
    const gifLabel = isRandom ? 'Aleatorio del pool' : (gif ? gif.name : (r.gifId || 'Pool aleatorio'));
    const cooldownLabel = (r.cooldownSec !== null && r.cooldownSec !== undefined) ? ` • ${r.cooldownSec}s` : '';
    return `
      <div class="al-rule-item" style="${enabled ? '' : 'opacity:0.55;'}" data-rule-id="${esc(r.id)}">
        <div class="al-rule-meta">
          <div>
            <strong>${esc(r.name || r.pattern)}</strong>
            <span class="tag">${esc(typeLabels[r.matchType] || r.matchType)}: <code>${esc(r.pattern)}</code></span>
            <span class="tag">P${esc(r.priority ?? 10)}</span>
          </div>
          <div style="color:var(--text-muted);">
            GIF: <strong>${esc(gifLabel)}</strong> • Cartelito: <code>${esc(r.textTemplate || '@{user}: {text}')}</code>
            ${r.durationSec ? ` • ${esc(r.durationSec)}s` : ''}${esc(cooldownLabel)}
          </div>
        </div>
        <div style="display:flex;gap:6px;">
          <button type="button" class="btn btn-sm btn-neutral-sm btn-toggle-rule" data-id="${esc(r.id)}" title="${enabled ? 'Pausar regla' : 'Activar regla'}" aria-label="Alternar regla">${uiIcon(enabled ? 'pause' : 'play')}</button>
          <button type="button" class="btn btn-sm btn-accent-sm btn-edit-rule" data-id="${esc(r.id)}" title="Editar regla" aria-label="Editar regla">${uiIcon('edit')}</button>
          <button type="button" class="btn btn-sm btn-danger-sm btn-delete-rule" data-id="${esc(r.id)}" title="Eliminar regla" aria-label="Eliminar regla">${uiIcon('trash')}</button>
        </div>
      </div>
    `;
  }).join('');
}

function renderAlertsListeners() {
  renderAlertsActiveStatus();
  if (!dom.alListenersList) return;
  const listeners = state.alertsStatus?.listeners || [];
  if (listeners.length === 0) {
    dom.alListenersList.innerHTML = '<div class="hint">Sin listeners activos. Se conectan automáticamente al iniciar un stream TikTok o desde el campo superior.</div>';
    return;
  }

  dom.alListenersList.innerHTML = listeners.map((l) => {
    const badgeCls = l.state === 'connected'
      ? 'badge-running'
      : (l.state === 'error' ? 'badge-error' : 'badge-starting');
    const lbl = l.state === 'connected'
      ? `Conectado (${l.messageCount || 0} msgs)`
      : (l.state === 'error' ? 'Error' : (l.state || 'Conectando'));

    return `
      <div class="al-listener-item">
        <div class="al-rule-meta">
          <div>
            <strong>@${esc(l.target)}</strong>
            <span class="tag">${esc(l.key)}</span>
          </div>
          ${l.lastError ? `<div style="color:var(--accent-red);font-size:0.75rem;">${esc(l.lastError)}</div>` : ''}
        </div>
        <div style="display:flex;align-items:center;gap:8px;">
          <span class="badge ${badgeCls}"><span class="dot"></span>${esc(lbl)}</span>
          <button type="button" class="btn btn-sm btn-danger-sm btn-disconnect-listener" data-key="${esc(l.key)}" title="Desconectar listener" aria-label="Desconectar">${uiIcon('stop')}</button>
        </div>
      </div>
    `;
  }).join('');
}

function renderAlertsChatFeed() {
  if (!dom.alRecentChatFeed) return;
  const feed = state.alertsChatFeed || [];
  if (feed.length === 0) {
    dom.alRecentChatFeed.innerHTML = '<div class="hint">Aún no han llegado mensajes de chat en esta sesión.</div>';
    return;
  }

  dom.alRecentChatFeed.innerHTML = feed.slice(-20).reverse().map((c) => `
    <div class="al-chat-line">
      <div><strong>@${esc(c.user || 'viewer')}:</strong> ${esc(c.text || '')}</div>
      <span class="hint">${esc(c.time || '')}</span>
    </div>
  `).join('');
}

function renderAlertsSection(forceForm = false) {
  const cfg = state.alertsConfig || {};
  if (dom.alertsEnabledTag) {
    dom.alertsEnabledTag.textContent = cfg.enabled !== false ? 'Activas' : 'Pausadas';
    dom.alertsEnabledTag.className = `tag ${cfg.enabled !== false ? 'tag-accent' : ''}`;
  }
  if (dom.alCurrentSoundHint) {
    dom.alCurrentSoundHint.textContent = cfg.defaultSoundUrl
      ? `Audio personalizado: ${decodeURIComponent(cfg.defaultSoundUrl.split('/').pop() || 'audio')}`
      : 'Usando timbre sintetizado integrado';
  }

  const editingForm = Boolean(document.getElementById('alertsConfigForm')?.querySelector(':focus'));
  if (forceForm || !editingForm) {
    if (dom.alEnabled) dom.alEnabled.checked = cfg.enabled !== false;
    if (dom.alBurnIn) dom.alBurnIn.checked = cfg.burnIn !== false;
    if (dom.alShowText) dom.alShowText.checked = cfg.showText !== false;
    if (dom.alSoundEnabled) dom.alSoundEnabled.checked = cfg.soundEnabled !== false;
    if (dom.alFallbackPool) dom.alFallbackPool.checked = cfg.fallbackOnNoMatch !== false;
    if (dom.alPoolMode && cfg.poolMode) dom.alPoolMode.value = cfg.poolMode;
    if (dom.alPosition && cfg.position) dom.alPosition.value = cfg.position;
    if (dom.alSizePx && cfg.sizePx) dom.alSizePx.value = cfg.sizePx;
    if (dom.alDurationSec && cfg.durationSec) dom.alDurationSec.value = cfg.durationSec;
    if (dom.alCooldownSec && cfg.cooldownSec !== undefined) dom.alCooldownSec.value = cfg.cooldownSec;
    if (dom.alPerUserCooldownSec && cfg.perUserCooldownSec !== undefined) dom.alPerUserCooldownSec.value = cfg.perUserCooldownSec;
    if (dom.alMaxQueueSize && cfg.maxQueueSize) dom.alMaxQueueSize.value = cfg.maxQueueSize;
    if (dom.alEulerKey) {
      dom.alEulerKey.placeholder = cfg.eulerSignApiKey
        ? `Guardada (${cfg.eulerSignApiKey}) — pega nueva para cambiar`
        : 'Vacío = tier gratuito comunitario';
    }
    if (dom.alClearEulerKeyBtn) {
      dom.alClearEulerKeyBtn.disabled = !cfg.eulerSignApiKey;
    }
  } else if (dom.alClearEulerKeyBtn) {
    dom.alClearEulerKeyBtn.disabled = !cfg.eulerSignApiKey;
  }

  renderAlertStreamTargets();
  renderAlertSoundControls();
  renderOverlayUrlAndPreview();
  renderAlertsGifsAndSelects();
  renderOnlineGifResults();
  renderAlertsRules();
  renderAlertsListeners();
  renderAlertsChatFeed();
}

function renderOnlineGifResults() {
  if (!dom.alOnlineResultsGrid) return;
  const items = state.onlineGifSearch.items || [];
  if (state.onlineGifSearch.loading) {
    dom.alOnlineResultsGrid.innerHTML = '<div class="hint" style="grid-column:1/-1;padding:12px;">Buscando GIFs en línea...</div>';
    return;
  }
  if (items.length === 0) {
    dom.alOnlineResultsGrid.innerHTML = state.onlineGifSearch.loadedOnce
      ? '<div class="hint" style="grid-column:1/-1;padding:10px;">Búsqueda sin resultados para ese término. Prueba otra palabra o cambia el proveedor.</div>'
      : '';
    return;
  }

  const placedUrls = new Set((state.alertsConfig?.gifs || []).map((g) => g.sourceUrl).filter(Boolean));
  dom.alOnlineResultsGrid.innerHTML = items.map((item) => {
    const isPlaced = placedUrls.has(item.url);
    return `
      <div class="al-online-card">
        <img src="${esc(item.previewUrl || item.url)}" alt="${esc(item.title)}" loading="lazy" />
        <div class="al-online-title" title="${esc(item.title)}">${esc(item.title)}</div>
        <span class="tag">${esc(item.source || 'GIF')}</span>
        <button
          type="button"
          class="btn btn-sm ${isPlaced ? 'btn-neutral-sm' : 'btn-accent-sm'} btn-place-online-gif"
          data-url="${esc(item.url)}"
          data-title="${esc(item.title)}"
          ${isPlaced ? 'disabled' : ''}
        >${isPlaced ? `${uiIcon('check')} En biblioteca` : `${uiIcon('plus')} Seleccionar GIF`}</button>
      </div>
    `;
  }).join('');
}

async function handleSearchOnlineGifs(overrideQuery = null) {
  if (state.onlineGifSearch.loading) return;
  const query = overrideQuery !== null
    ? String(overrideQuery).trim()
    : (dom.alOnlineSearchInput?.value.trim() || '');
  const source = dom.alOnlineSourceSelect?.value || 'all';

  state.onlineGifSearch.loading = true;
  state.onlineGifSearch.loadedOnce = true;
  if (dom.alOnlineSearchBtn) {
    dom.alOnlineSearchBtn.disabled = true;
    dom.alOnlineSearchBtn.textContent = 'Buscando...';
  }
  renderOnlineGifResults();

  try {
    const params = new URLSearchParams({ q: query, source, limit: '18' });
    const data = await apiJson(`/api/alerts/search?${params.toString()}`);
    state.onlineGifSearch.items = Array.isArray(data.items) ? data.items : [];
    if (dom.alOnlineResultsHint) {
      dom.alOnlineResultsHint.textContent = state.onlineGifSearch.items.length > 0
        ? `Mostrando ${state.onlineGifSearch.items.length} GIFs${query ? ` para "${query}"` : ' populares'}. Pulsa "Seleccionar GIF" para añadirlo a tu biblioteca.`
        : `Búsqueda sin resultados para "${query}". Prueba términos como "hype", "fire", "dance" o "cat".`;
    }
  } catch (err) {
    notify(err.message, true);
    state.onlineGifSearch.items = [];
  } finally {
    state.onlineGifSearch.loading = false;
    if (dom.alOnlineSearchBtn) {
      dom.alOnlineSearchBtn.disabled = false;
      dom.alOnlineSearchBtn.textContent = 'Buscar';
    }
    renderOnlineGifResults();
  }
}

async function handlePlaceGifUrl(url, name, triggerBtn = null) {
  if (!url) {
    notify('Ingresa una URL válida de GIF/WebP.', true);
    return;
  }
  const origHtml = triggerBtn ? triggerBtn.innerHTML : '';
  if (triggerBtn) {
    triggerBtn.disabled = true;
    triggerBtn.textContent = 'Bajando...';
  }

  try {
    const data = await apiJson('/api/alerts/gifs/import-url', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url, name })
    });
    if (data.config) state.alertsConfig = data.config;
    renderAlertsSection(false);
    if (data.gif?.id) {
      if (dom.alRuleGifSelect) dom.alRuleGifSelect.value = data.gif.id;
      if (dom.alTestGifId) dom.alTestGifId.value = data.gif.id;
    }
    if (triggerBtn === dom.alImportUrlBtn && dom.alDirectGifUrlInput) {
      dom.alDirectGifUrlInput.value = '';
    }
    notify(`GIF "${data.gif?.name || name || 'Online'}" colocado y listo en Alertas.`);
  } catch (err) {
    notify(err.message, true);
    if (triggerBtn) {
      triggerBtn.disabled = false;
      triggerBtn.innerHTML = origHtml;
    }
  } finally {
    if (triggerBtn === dom.alImportUrlBtn) {
      triggerBtn.disabled = false;
      triggerBtn.innerHTML = origHtml;
    }
  }
}

function syncRulePoolModeUI() {
  if (!dom.alRuleGifSelect || !dom.alRulePoolMode) return;
  dom.alRuleGifSelect.disabled = dom.alRulePoolMode.value === 'random';
}

function handleResetRuleForm() {
  state.editingRuleId = null;
  if (dom.alRuleName) dom.alRuleName.value = '';
  if (dom.alRuleMatchType) dom.alRuleMatchType.value = 'contains';
  if (dom.alRulePattern) dom.alRulePattern.value = '';
  if (dom.alRuleGifSelect) dom.alRuleGifSelect.value = '';
  if (dom.alRuleTemplate) dom.alRuleTemplate.value = '@{user}: {text}';
  if (dom.alRuleDuration) dom.alRuleDuration.value = '';
  if (dom.alRulePoolMode) dom.alRulePoolMode.value = 'fixed';
  if (dom.alRulePriority) dom.alRulePriority.value = '10';
  if (dom.alRuleCooldown) dom.alRuleCooldown.value = '';
  syncRulePoolModeUI();
  if (dom.alRuleCancelBtn) dom.alRuleCancelBtn.style.display = 'none';
  if (dom.alRuleSaveBtn) dom.alRuleSaveBtn.textContent = 'Guardar Regla';
}

async function handleClearEulerKey() {
  if (!state.alertsConfig?.eulerSignApiKey) return;
  if (!confirm('¿Quitar la EulerStream API Key guardada y volver al tier gratuito comunitario?')) return;
  try {
    await apiJson('/api/alerts/config', {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ eulerSignApiKey: '' })
    });
    if (dom.alEulerKey) dom.alEulerKey.value = '';
    await refreshAlertsState(true);
    notify('EulerStream API Key eliminada.');
  } catch (err) {
    notify(err.message, true);
  }
}

async function handleSelectAlertSound(url) {
  try {
    await apiJson('/api/alerts/config', {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ defaultSoundUrl: url })
    });
    await refreshAlertsState(false);
    notify(url ? 'Audio de alerta seleccionado.' : 'Usando timbre sintetizado integrado.');
  } catch (err) {
    notify(err.message, true);
  }
}

async function handleDeleteAlertSound() {
  const url = dom.alSoundSelect?.value || state.alertsConfig?.defaultSoundUrl || '';
  if (!url) return;
  const filename = decodeURIComponent(url.split('/').pop() || '');
  if (!filename || !confirm(`¿Eliminar definitivamente el audio "${filename}"?`)) return;
  try {
    const data = await apiJson(`/api/alerts/sounds/${encodeURIComponent(filename)}`, { method: 'DELETE' });
    if (Array.isArray(data.sounds)) state.alertSounds = data.sounds;
    if (data.config) state.alertsConfig = data.config;
    renderAlertsSection(false);
    notify(`Audio "${filename}" eliminado.`);
  } catch (err) {
    notify(err.message, true);
  }
}

function handleTestAlertSound() {
  const url = dom.alSoundSelect?.value || state.alertsConfig?.defaultSoundUrl || '';
  if (url) {
    try {
      const a = new Audio(url);
      a.volume = 0.75;
      a.play().catch(() => notify('El navegador bloqueó la reproducción automática.', true));
      return;
    } catch {}
  }
  try {
    const Ctx = window.AudioContext || window.webkitAudioContext;
    if (!Ctx) return notify('Web Audio no disponible en este navegador.', true);
    const ctx = new Ctx();
    const now = ctx.currentTime;
    [587.33, 880].forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = 'triangle';
      osc.frequency.setValueAtTime(freq, now + idx * 0.08);
      gain.gain.setValueAtTime(0.001, now + idx * 0.08);
      gain.gain.exponentialRampToValueAtTime(0.11, now + idx * 0.08 + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + idx * 0.08 + 0.24);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + idx * 0.08);
      osc.stop(now + idx * 0.08 + 0.26);
    });
  } catch {
    notify('No se pudo reproducir el timbre.', true);
  }
}

async function handleClearAlertQueue() {
  try {
    await apiJson('/api/alerts/clear', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ streamId: 'all' })
    });
    await refreshAlertsState(false);
    notify('Alertas activas y cola limpiadas.');
  } catch (err) {
    notify(err.message, true);
  }
}

async function handleSaveAlertsConfig() {
  if (!dom.alSaveConfigBtn) return;
  dom.alSaveConfigBtn.disabled = true;
  dom.alSaveConfigBtn.textContent = '⏳ Guardando...';

  try {
    const payload = {
      enabled: Boolean(dom.alEnabled?.checked),
      burnIn: Boolean(dom.alBurnIn?.checked),
      showText: Boolean(dom.alShowText?.checked),
      soundEnabled: Boolean(dom.alSoundEnabled?.checked),
      fallbackOnNoMatch: Boolean(dom.alFallbackPool?.checked),
      poolMode: dom.alPoolMode?.value || 'shuffle_no_repeat',
      position: dom.alPosition?.value || 'top_center',
      sizePx: Number(dom.alSizePx?.value) || 200,
      durationSec: Number(dom.alDurationSec?.value) || 4,
      cooldownSec: Number(dom.alCooldownSec?.value ?? 4),
      perUserCooldownSec: Number(dom.alPerUserCooldownSec?.value ?? 6),
      maxQueueSize: Number(dom.alMaxQueueSize?.value) || 12
    };
    const eulerKey = dom.alEulerKey?.value.trim();
    if (eulerKey) {
      payload.eulerSignApiKey = eulerKey;
    }

    const data = await apiJson('/api/alerts/config', {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });
    if (data.config) state.alertsConfig = data.config;
    if (dom.alEulerKey) dom.alEulerKey.value = '';
    renderAlertsSection(true);
    updateLayoutPreview();
    notify('Configuración de alertas guardada.');
  } catch (err) {
    notify(err.message, true);
  } finally {
    dom.alSaveConfigBtn.disabled = false;
    dom.alSaveConfigBtn.innerHTML = `${uiIcon('save')} <span>Guardar Configuración de Alertas</span>`;
  }
}

async function handleUploadAlertGif() {
  const file = dom.alGifFileInput?.files?.[0];
  if (!file) {
    notify('Selecciona un archivo .gif, .webp o .png primero.', true);
    return;
  }
  dom.alUploadGifBtn.disabled = true;
  dom.alUploadGifBtn.textContent = 'Procesando...';
  try {
    const dataBase64 = await readFileAsDataURL(file);
    const name = dom.alGifNameInput?.value.trim() || file.name.replace(/\.[^.]+$/, '');
    await apiJson('/api/alerts/gifs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name, filename: file.name, dataBase64 })
    });
    await refreshAlertsState(false);
    if (dom.alGifNameInput) dom.alGifNameInput.value = '';
    if (dom.alGifFileInput) dom.alGifFileInput.value = '';
    notify(`GIF "${name}" añadido y optimizado para FFmpeg.`);
  } catch (err) {
    notify(err.message, true);
  } finally {
    dom.alUploadGifBtn.disabled = false;
    dom.alUploadGifBtn.textContent = 'Subir GIF';
  }
}

async function handleUploadAlertSound() {
  const file = dom.alSoundFile?.files?.[0];
  if (!file) {
    notify('Selecciona un archivo .mp3, .wav u .ogg primero.', true);
    return;
  }
  dom.alUploadSoundBtn.disabled = true;
  try {
    const dataBase64 = await readFileAsDataURL(file);
    await apiJson('/api/alerts/sounds', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ filename: file.name, dataBase64 })
    });
    await refreshAlertsState(false);
    if (dom.alSoundFile) dom.alSoundFile.value = '';
    notify('Audio de alerta actualizado.');
  } catch (err) {
    notify(err.message, true);
  } finally {
    dom.alUploadSoundBtn.disabled = false;
  }
}

async function handleSaveAlertRule() {
  const pattern = dom.alRulePattern?.value.trim() || '';
  if (!pattern) {
    notify('Escribe la palabra clave o patrón de la regla.', true);
    return;
  }
  dom.alRuleSaveBtn.disabled = true;
  try {
    const poolMode = dom.alRulePoolMode?.value === 'random' ? 'random' : 'fixed';
    const rawCd = dom.alRuleCooldown?.value;
    const payload = {
      name: dom.alRuleName?.value.trim() || pattern,
      matchType: dom.alRuleMatchType?.value || 'contains',
      pattern,
      gifId: poolMode === 'random' ? '' : (dom.alRuleGifSelect?.value || ''),
      poolMode,
      priority: dom.alRulePriority?.value !== '' ? Number(dom.alRulePriority.value) : 10,
      cooldownSec: rawCd !== undefined && rawCd !== '' ? Number(rawCd) : null,
      textTemplate: dom.alRuleTemplate?.value.trim() || '@{user}: {text}',
      durationSec: dom.alRuleDuration?.value ? Number(dom.alRuleDuration.value) : null
    };
    const isEdit = Boolean(state.editingRuleId);
    const url = isEdit ? `/api/alerts/rules/${encodeURIComponent(state.editingRuleId)}` : '/api/alerts/rules';
    await apiJson(url, {
      method: isEdit ? 'PUT' : 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });
    await refreshAlertsState(false);
    handleResetRuleForm();
    notify(isEdit ? 'Regla actualizada.' : 'Regla añadida.');
  } catch (err) {
    notify(err.message, true);
  } finally {
    dom.alRuleSaveBtn.disabled = false;
  }
}

async function handleTriggerAlertTest(opts = {}) {
  try {
    const isDefaultPreset = Boolean(opts.defaultPreset);
    const streamId = opts.streamId || dom.alTestTarget?.value || 'all';
    const user = opts.user || (isDefaultPreset ? 'AlertaDemo9X' : (dom.alTestUser?.value.trim() || 'Fans9X'));
    const text = opts.text !== undefined
      ? opts.text
      : (isDefaultPreset ? 'Prueba de alerta predeterminada' : (dom.alTestMsg?.value.trim() || '¡Prueba en vivo!'));
    const gifId = opts.gifId !== undefined ? opts.gifId : (isDefaultPreset ? null : (dom.alTestGifId?.value || null));
    const eventLabel = isDefaultPreset ? 'alerta predeterminada' : 'mensaje simulado';
    await apiJson('/api/alerts/test', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ streamId, user, text, gifId: gifId || null })
    });
    const fb = document.getElementById('alTestLastFeedback');
    if (fb) {
      fb.textContent = `Última prueba (${eventLabel}): @${user} — "${text}" (destino: ${streamId}).`;
      fb.style.display = 'block';
    }
    notify(`Enviada (${eventLabel}): @${user} — "${text}".`);
  } catch (err) {
    notify(err.message, true);
  }
}

async function handleConnectManualChat() {
  const target = dom.alManualUserInput?.value.trim() || '';
  if (!target) {
    notify('Escribe el @usuario de TikTok que está en vivo.', true);
    return;
  }
  dom.alConnectManualBtn.disabled = true;
  try {
    const result = await apiJson('/api/alerts/connect', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ key: 'manual', target })
    });
    if (result.status) {
      state.alertsStatus = result.status;
      renderAlertsActiveStatus();
    }
    notify(result.listener?.state === 'connected'
      ? `Chat conectado a @${target.replace(/^@+/, '')}.`
      : 'Solicitud de conexión enviada. Consulta el estado del chat.');
  } catch (err) {
    notify(err.message, true);
  } finally {
    dom.alConnectManualBtn.disabled = false;
  }
}

async function handleDisconnectManualChat(key = 'manual') {
  try {
    await apiJson('/api/alerts/disconnect', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ key })
    });
    notify(`Chat ${key} desconectado.`);
  } catch (err) {
    notify(err.message, true);
  }
}

// --- Event Delegation ---
function bindEvents() {
  document.addEventListener('click', (e) => {
    const pwBtn = e.target.closest('.pw-toggle-btn');
    if (!pwBtn) return;
    const targetId = pwBtn.dataset.togglePw;
    const input = targetId
      ? document.getElementById(targetId)
      : pwBtn.closest('.input-pw-wrap')?.querySelector('input');
    if (!input) return;
    const nextType = input.type === 'password' ? 'text' : 'password';
    input.type = nextType;
    pwBtn.innerHTML = uiIcon(nextType === 'text' ? 'eye-off' : 'eye');
  });

  dom.accPlatform.addEventListener('change', syncAccountFormFields);
  dom.accAuthType.addEventListener('change', syncAccountFormFields);
  dom.accCookiesFile.addEventListener('change', (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    loadCookieFileIntoTextarea(file, dom.accCookiesJson, dom.accCookiesDetectBox, true);
  });
  if (dom.accCookiesJson) {
    dom.accCookiesJson.addEventListener('input', () => {
      updateCookieDetectionBox(dom.accCookiesJson.value, dom.accCookiesDetectBox);
    });
  }
  const accountFormEl = document.getElementById('accountForm') || dom.accCookiesArea;
  if (accountFormEl) {
    accountFormEl.addEventListener('dragover', (e) => {
      if (e.dataTransfer?.types && Array.from(e.dataTransfer.types).includes('Files')) {
        e.preventDefault();
        dom.accCookiesArea?.classList.add('drag-over');
      }
    });
    accountFormEl.addEventListener('dragleave', (e) => {
      if (!accountFormEl.contains(e.relatedTarget)) {
        dom.accCookiesArea?.classList.remove('drag-over');
      }
    });
    accountFormEl.addEventListener('drop', (e) => {
      const file = e.dataTransfer?.files?.[0];
      if (!file) return;
      e.preventDefault();
      dom.accCookiesArea?.classList.remove('drag-over');
      loadCookieFileIntoTextarea(file, dom.accCookiesJson, dom.accCookiesDetectBox, true);
    });
  }
  dom.saveAccountBtn.addEventListener('click', handleSaveAccount);
  if (dom.slAuthStartBtn) {
    dom.slAuthStartBtn.addEventListener('click', () =>
      startStreamlabsOAuthFlow(dom.slAuthStartBtn, dom.slRedirectBox, dom.accStreamlabsStatus)
    );
  }
  if (dom.slExchangeBtn) {
    dom.slExchangeBtn.addEventListener('click', () =>
      exchangeStreamlabsOAuthCode({
        codeInput: dom.slCallbackUrl,
        tokenInput: dom.accStreamlabsToken,
        redirectBox: dom.slRedirectBox,
        statusEl: dom.accStreamlabsStatus,
        btn: dom.slExchangeBtn
      })
    );
  }

  dom.accountSelect.addEventListener('change', syncSelectedAccountUI);
  if (dom.streamUseVpn) {
    dom.streamUseVpn.addEventListener('change', () => {
      updateStreamRouteHint();
      renderStreamLaunchError(null);
    });
  }
  if (dom.streamLaunchErrorBanner) {
    dom.streamLaunchErrorBanner.addEventListener('click', (e) => {
      const btn = e.target.closest('button[data-err-act]');
      if (!btn) return;
      const act = btn.dataset.errAct;
      if (act === 'open-vpn') {
        switchTab('vpn');
      } else if (act === 'force-direct' && dom.streamUseVpn) {
        dom.streamUseVpn.value = 'false';
        updateStreamRouteHint();
        renderStreamLaunchError(null);
        notify('Enrutamiento cambiado a Sin VPN (directo). Puedes pulsar Iniciar Transmisión.');
      }
    });
  }
  dom.modeSelect.addEventListener('change', updateLayoutPreview);
  if (dom.sourceKindSwitch) {
    dom.sourceKindSwitch.addEventListener('click', (e) => {
      const btn = e.target.closest('.kind-btn[data-kind]');
      if (!btn || !dom.modeSelect) return;
      const wantDance = btn.dataset.kind === 'dance_party';
      dom.modeSelect.value = wantDance ? 'dance_party' : (state.lastRestreamMode || 'vertical_blur');
      updateLayoutPreview();
    });
  }
  dom.donEnabled.addEventListener('change', syncDonationFormFields);
  dom.donPosition.addEventListener('change', updateLayoutPreview);
  dom.donDisplayMode.addEventListener('change', syncDonationFormFields);
  if (dom.streamAlertsEnabled) {
    dom.streamAlertsEnabled.addEventListener('change', updateLayoutPreview);
  }
  if (dom.dpStyleSelect) dom.dpStyleSelect.addEventListener('change', updateLayoutPreview);
  if (dom.dpLangSelect) dom.dpLangSelect.addEventListener('change', syncWar3dVisualSelectors);
  if (dom.dpNativeGiftGoal) dom.dpNativeGiftGoal.addEventListener('change', syncWar3dVisualSelectors);
  if (dom.rsNativeGiftGoal) dom.rsNativeGiftGoal.addEventListener('change', updateLayoutPreview);
  if (dom.dpResetGiftLabelsBtn) {
    dom.dpResetGiftLabelsBtn.addEventListener('click', () => {
      if (dom.dpGiftHudTitle) dom.dpGiftHudTitle.value = '';
      setGiftLabelsToForm({});
      syncWar3dVisualSelectors();
      notify('Textos de regalos restaurados al valor por defecto.');
    });
  }
  if (dom.dpSyncGoalDescBtn) {
    dom.dpSyncGoalDescBtn.addEventListener('click', () => {
      if (dom.dpNativeGoalDesc) dom.dpNativeGoalDesc.value = buildAutoNativeGoalDesc();
    });
  }
  if (dom.dpPreview3dBtn) dom.dpPreview3dBtn.addEventListener('click', handleLoadWarPreview3D);
  if (dom.dpPreview3dRetryBtn) dom.dpPreview3dRetryBtn.addEventListener('click', handleLoadWarPreview3D);
  if (dom.dancePartyBox) {
    dom.dancePartyBox.addEventListener('click', (e) => {
      const modeTile = e.target.closest('.war3d-mode-tile');
      if (modeTile && dom.dpStyleSelect) {
        dom.dpStyleSelect.value = modeTile.dataset.warStyle || 'faction_war';
        updateLayoutPreview();
        window.Projecto9xMotion?.pulseElement?.(modeTile);
        if (dom.dpStyleSelect.value === 'vtuber_flow') {
          window.Projecto9xMotion?.animateDrawer?.(document.getElementById('vtuberStudioBox'));
        }
        return;
      }
      const posBtn = e.target.closest('.war3d-pos-btn');
      if (posBtn && dom.dpGiftHudSelect && dom.dpGiftHudPos) {
        dom.dpGiftHudSelect.value = posBtn.dataset.hudMode || 'floating';
        dom.dpGiftHudPos.value = posBtn.dataset.hudPos || 'top_left';
        syncWar3dVisualSelectors();
        window.Projecto9xMotion?.pulseElement?.(posBtn);
        return;
      }
      const preset = e.target.closest('.btn-dp-preset');
      if (!preset) return;
      if (dom.dpTeamA) dom.dpTeamA.value = preset.dataset.teamA || '';
      if (dom.dpTeamB) dom.dpTeamB.value = preset.dataset.teamB || '';
    });
  }
  if (dom.tiktokTitle) dom.tiktokTitle.addEventListener('input', checkLivePolicyGuard);
  if (dom.donText) dom.donText.addEventListener('input', checkLivePolicyGuard);
  if (dom.antiRestrictionChk) dom.antiRestrictionChk.addEventListener('change', checkLivePolicyGuard);
  if (dom.dpMusicSelect) dom.dpMusicSelect.addEventListener('change', syncDanceDeleteButtonState);
  if (dom.dpUploadMusicBtn) dom.dpUploadMusicBtn.addEventListener('click', () => dom.dpMusicUploadInput?.click());
  if (dom.dpMusicUploadInput) dom.dpMusicUploadInput.addEventListener('change', handleUploadDanceMusic);
  if (dom.dpDeleteMusicBtn) dom.dpDeleteMusicBtn.addEventListener('click', handleDeleteDanceMusic);
  dom.launchStreamBtn.addEventListener('click', handleLaunchStream);
  if (dom.stopAllStreamsBtn) {
    dom.stopAllStreamsBtn.addEventListener('click', handleStopAllStreams);
  }

  if (dom.monDonEnabled) dom.monDonEnabled.addEventListener('change', syncMonitorDonationFields);
  if (dom.monDonDisplayMode) dom.monDonDisplayMode.addEventListener('change', syncMonitorDonationFields);
  if (dom.monAccountSelect) dom.monAccountSelect.addEventListener('change', syncMonitorPlatformUI);
  if (dom.saveMonitorBtn) {
    dom.saveMonitorBtn.addEventListener('click', () => handleSaveMonitor({ startPaused: false }));
  }
  document.getElementById('saveMonitorPausedBtn')?.addEventListener('click', () => handleSaveMonitor({ startPaused: true }));
  for (const inp of [dom.monChannelUrl, dom.monAccountSelect, dom.monIntervalSec]) {
    inp?.addEventListener('input', updateMonitorRuleSummary);
    inp?.addEventListener('change', updateMonitorRuleSummary);
  }
  updateMonitorRuleSummary();

  dom.streamsContainer.addEventListener('click', (e) => {
    const btn = e.target.closest('button');
    if (!btn) return;
    const id = btn.dataset.id;
    if (!id) return;

    if (btn.classList.contains('btn-stop-stream')) handleStopStream(id, btn);
    else if (btn.classList.contains('btn-relaunch-stream')) handleRelaunchStream(id, btn);
    else if (btn.classList.contains('btn-remove-stream')) handleRemoveStream(id);
    else if (btn.classList.contains('btn-clone-stream')) handleCloneStreamToForm(id);
    else if (btn.classList.contains('btn-save-don')) handleUpdateDonationText(id, btn);
    else if (btn.classList.contains('btn-toggle-don')) handleToggleDonationBanner(id, btn);
    else if (btn.classList.contains('btn-apply-live-goal')) handleUpdateStreamLiveGoal(id, btn, true);
    else if (btn.classList.contains('btn-cancel-live-goal')) handleUpdateStreamLiveGoal(id, btn, false);
    else if (btn.classList.contains('btn-toggle-logs')) handleToggleLogs(id);
    else if (btn.classList.contains('btn-copy-logs')) handleCopyLogs(id);
    else if (btn.classList.contains('btn-dp-style')) handleDanceHotSwapStyle(id, btn.dataset.dpStyle || '', btn);
    else if (btn.classList.contains('btn-dp-hud')) handleDanceHotSwapHud(id, btn.dataset.dpHud || '', btn.dataset.dpPos || 'top_left', btn);
    else if (btn.classList.contains('btn-dp-teams')) handleDanceLiveTeamsUpdate(id, btn);
    else if (btn.classList.contains('btn-dp-test')) handleDanceTestAction(id, btn);
  });

  dom.streamsContainer.addEventListener('change', (e) => {
    const chk = e.target.closest('.chk-log-errors');
    if (!chk?.dataset.id) return;
    const sid = chk.dataset.id;
    if (chk.checked) state.openLogErrorFilter.add(sid);
    else state.openLogErrorFilter.delete(sid);
    const drawer = document.getElementById(`logs-${sid}`);
    if (drawer) {
      for (const line of drawer.querySelectorAll('.log-entry')) {
        line.style.display = (chk.checked && line.classList.contains('log-info')) ? 'none' : '';
      }
    }
  });

  dom.streamsContainer.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter') return;
    const inp = e.target.closest('.don-live-input');
    if (!inp?.dataset.id) return;
    e.preventDefault();
    const btn = inp.closest('.live-donation-bar')?.querySelector('.btn-save-don');
    if (btn) handleUpdateDonationText(inp.dataset.id, btn);
  });

  if (dom.monitorsContainer) {
    dom.monitorsContainer.addEventListener('click', (e) => {
      const btn = e.target.closest('button');
      if (!btn) return;
      const id = btn.dataset.id;
      if (!id) return;

      if (btn.classList.contains('btn-check-monitor')) handleCheckMonitorNow(id, btn);
      else if (btn.classList.contains('btn-edit-monitor')) {
        if (state.openMonitorEdits.has(id)) state.openMonitorEdits.delete(id);
        else state.openMonitorEdits.add(id);
        renderMonitors(true);
      } else if (btn.classList.contains('btn-cancel-edit-mon')) {
        state.openMonitorEdits.delete(id);
        renderMonitors(true);
      } else if (btn.classList.contains('btn-save-edit-mon')) {
        handleSaveMonitorEdit(id, btn);
      } else if (btn.classList.contains('btn-toggle-monitor')) handleToggleMonitor(id, btn);
      else if (btn.classList.contains('btn-delete-monitor')) handleDeleteMonitor(id);
    });
  }

  dom.accountsContainer.addEventListener('change', (e) => {
    const fileInp = e.target.closest('.acc-edit-cookies-file');
    if (!fileInp) return;
    const file = fileInp.files?.[0];
    if (!file) return;
    const field = fileInp.closest('.field');
    const textarea = field?.querySelector('.acc-edit-cookies');
    const detectBox = field?.querySelector('.acc-edit-cookies-detect');
    if (!textarea) return;
    loadCookieFileIntoTextarea(file, textarea, detectBox, false);
  });

  dom.accountsContainer.addEventListener('input', (e) => {
    const textarea = e.target.closest('.acc-edit-cookies');
    if (!textarea) return;
    const detectBox = textarea.closest('.field')?.querySelector('.acc-edit-cookies-detect');
    updateCookieDetectionBox(textarea.value, detectBox);
  });

  dom.accountsContainer.addEventListener('dragover', (e) => {
    const dropzone = e.target.closest('.acc-edit-cookies-dropzone');
    if (!dropzone) return;
    e.preventDefault();
    dropzone.classList.add('drag-over');
  });

  dom.accountsContainer.addEventListener('dragleave', (e) => {
    const dropzone = e.target.closest('.acc-edit-cookies-dropzone');
    if (!dropzone) return;
    if (!dropzone.contains(e.relatedTarget)) {
      dropzone.classList.remove('drag-over');
    }
  });

  dom.accountsContainer.addEventListener('drop', (e) => {
    const dropzone = e.target.closest('.acc-edit-cookies-dropzone');
    if (!dropzone) return;
    const file = e.dataTransfer?.files?.[0];
    if (!file) return;
    e.preventDefault();
    dropzone.classList.remove('drag-over');
    const textarea = dropzone.querySelector('.acc-edit-cookies');
    const detectBox = dropzone.querySelector('.acc-edit-cookies-detect');
    loadCookieFileIntoTextarea(file, textarea, detectBox, false);
  });

  dom.accountsContainer.addEventListener('click', (e) => {
    const btn = e.target.closest('button');
    if (!btn) return;
    const id = btn.dataset.id;
    if (!id) return;

    if (btn.classList.contains('btn-acc-yt-oauth')) {
      startProjectedYouTubeOAuth(btn.dataset.channel, btn);
    } else if (btn.classList.contains('btn-acc-open-ks')) {
      openKidsShortsChannels(btn.dataset.channel);
    } else if (btn.classList.contains('btn-verify-acc')) handleVerifyAccount(id, btn);
    else if (btn.classList.contains('btn-sl-oauth-edit')) {
      const card = btn.closest('.account-card');
      startStreamlabsOAuthFlow(
        btn,
        card?.querySelector('.acc-edit-sl-oauth-box'),
        card?.querySelector('.acc-edit-sl-status')
      );
    } else if (btn.classList.contains('btn-sl-exchange-edit')) {
      const card = btn.closest('.account-card');
      exchangeStreamlabsOAuthCode({
        codeInput: card?.querySelector('.acc-edit-sl-callback'),
        tokenInput: card?.querySelector('.acc-edit-sl-token'),
        redirectBox: card?.querySelector('.acc-edit-sl-oauth-box'),
        statusEl: card?.querySelector('.acc-edit-sl-status'),
        btn
      });
    } else if (btn.classList.contains('btn-sl-search-cat')) {
      handleSearchStreamlabsCategories(id, btn);
    } else if (btn.classList.contains('btn-edit-acc')) {
      if (state.openAccountEdits.has(id)) state.openAccountEdits.delete(id);
      else state.openAccountEdits.add(id);
      renderAccounts();
    } else if (btn.classList.contains('btn-cancel-edit-acc')) {
      state.openAccountEdits.delete(id);
      renderAccounts();
    } else if (btn.classList.contains('btn-save-edit-acc')) {
      handleSaveAccountEdit(id, btn);
    } else if (btn.classList.contains('btn-delete-acc')) {
      handleDeleteAccount(id);
    }
  });

  window.addEventListener('message', (ev) => {
    if (!ev.data || ev.data.type !== 'p9x_youtube_oauth_done') return;
    if (ev.data.ok) {
      refreshAccountsFromServer();
    }
  });

  // PIN Modals
  if (dom.pinBtn) dom.pinBtn.addEventListener('click', openPinConfigModal);
  if (dom.pinUnlockBtn) dom.pinUnlockBtn.addEventListener('click', handlePinUnlock);
  if (dom.pinUnlockInput) {
    dom.pinUnlockInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') handlePinUnlock();
    });
  }
  if (dom.pinConfigInput) {
    dom.pinConfigInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') handlePinSave();
    });
  }
  if (dom.pinSaveBtn) dom.pinSaveBtn.addEventListener('click', handlePinSave);
  if (dom.pinDisableBtn) dom.pinDisableBtn.addEventListener('click', handlePinDisable);
  if (dom.pinLogoutBtn) dom.pinLogoutBtn.addEventListener('click', handlePinLogout);
  if (dom.pinCloseModalBtn) dom.pinCloseModalBtn.addEventListener('click', closePinConfigModal);
  if (dom.pinConfigModal) {
    dom.pinConfigModal.addEventListener('click', (e) => {
      if (e.target === dom.pinConfigModal) closePinConfigModal();
    });
  }
  document.addEventListener('focusin', (e) => {
    const modal = activePinModal();
    if (modal && !modal.contains(e.target)) focusPinModal(modal);
  });
  document.addEventListener('keydown', (e) => {
    const modal = activePinModal();
    if (!modal) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopImmediatePropagation();
      if (modal === dom.pinConfigModal) closePinConfigModal();
    } else if (e.key === 'Tab') {
      const controls = pinModalControls(modal);
      const first = controls[0];
      const last = controls.at(-1);
      const active = document.activeElement;
      if (!controls.includes(active) || active === (e.shiftKey ? first : last)) {
        e.preventDefault();
        ((e.shiftKey ? last : first) || modal).focus({ preventScroll: true });
      }
    }
  }, true);

  // Discover & Radar Events
  if (dom.discoverSearchBtn) {
    dom.discoverSearchBtn.addEventListener('click', () => handleDiscoverSearch(false));
  }
  if (dom.discoverLookupBtn) {
    dom.discoverLookupBtn.addEventListener('click', () => handleDiscoverLookup());
  }
  if (dom.discoverRefreshBtn) {
    dom.discoverRefreshBtn.addEventListener('click', () => {
      if (state.discover.lastMode === 'lookup') {
        handleDiscoverLookup(state.discover.lastLookupTarget || '');
      } else {
        handleDiscoverSearch(true);
      }
    });
  }
  if (dom.discoverKeyword) {
    dom.discoverKeyword.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        const val = dom.discoverKeyword.value.trim();
        if (val.startsWith('@') || val.includes('youtube.com/') || val.includes('youtu.be/')) {
          handleDiscoverLookup(val);
        } else {
          handleDiscoverSearch(false);
        }
      }
    });
  }
  if (dom.discoverPresets) {
    dom.discoverPresets.addEventListener('click', (e) => {
      const chip = e.target.closest('.preset-chip');
      if (!chip) return;
      const kw = chip.dataset.keyword || '';
      if (!kw) return;
      dom.discoverPresets.querySelectorAll('.preset-chip').forEach((c) => c.classList.toggle('active', c === chip));
      dom.discoverKeyword.value = kw;
      handleDiscoverSearch(false, kw);
    });
  }
  if (dom.radarAddBtn) {
    dom.radarAddBtn.addEventListener('click', handleAddRadarCreator);
  }
  for (const inp of [dom.radarHandleInput, dom.radarNoteInput]) {
    if (!inp) continue;
    inp.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        handleAddRadarCreator();
      }
    });
  }
  if (dom.radarCheckBtn) {
    dom.radarCheckBtn.addEventListener('click', () => loadRadarStatus(true));
  }
  if (dom.radarList) {
    dom.radarList.addEventListener('click', handleDiscoverCardAction);
    dom.radarList.addEventListener('keydown', (e) => {
      if (!e.target.classList?.contains('radar-edit-note-input')) return;
      if (e.key === 'Enter') {
        e.preventDefault();
        const saveBtn = e.target.closest('.radar-note-editor')?.querySelector('button[data-action="save-note"]');
        if (saveBtn) saveBtn.click();
      } else if (e.key === 'Escape') {
        state.editingRadarHandle = null;
        renderRadarList();
      }
    });
  }
  if (dom.discoverResultsGrid) {
    dom.discoverResultsGrid.addEventListener('click', handleDiscoverCardAction);
  }

  // Alerts GIF Tab Events
  if (dom.alOnlineSearchBtn) dom.alOnlineSearchBtn.addEventListener('click', () => handleSearchOnlineGifs());
  if (dom.alOnlineSourceSelect) dom.alOnlineSourceSelect.addEventListener('change', () => handleSearchOnlineGifs());
  if (dom.alOnlineSearchInput) {
    dom.alOnlineSearchInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        handleSearchOnlineGifs();
      }
    });
  }
  if (dom.alOnlinePresets) {
    dom.alOnlinePresets.addEventListener('click', (e) => {
      const chip = e.target.closest('.preset-chip');
      if (!chip) return;
      const q = chip.dataset.gifq ?? '';
      dom.alOnlinePresets.querySelectorAll('.preset-chip').forEach((c) => c.classList.toggle('active', c === chip));
      if (dom.alOnlineSearchInput) dom.alOnlineSearchInput.value = q;
      handleSearchOnlineGifs(q);
    });
  }
  if (dom.alImportUrlBtn) {
    dom.alImportUrlBtn.addEventListener('click', () => {
      const url = dom.alDirectGifUrlInput?.value.trim() || '';
      const name = dom.alGifNameInput?.value.trim() || '';
      handlePlaceGifUrl(url, name, dom.alImportUrlBtn);
    });
  }
  if (dom.alOnlineResultsGrid) {
    dom.alOnlineResultsGrid.addEventListener('click', (e) => {
      const btn = e.target.closest('.btn-place-online-gif');
      if (!btn) return;
      handlePlaceGifUrl(btn.dataset.url || '', btn.dataset.title || '', btn);
    });
  }
  if (dom.alSaveConfigBtn) dom.alSaveConfigBtn.addEventListener('click', handleSaveAlertsConfig);
  if (dom.alClearEulerKeyBtn) dom.alClearEulerKeyBtn.addEventListener('click', handleClearEulerKey);
  if (dom.alUploadGifBtn) dom.alUploadGifBtn.addEventListener('click', handleUploadAlertGif);
  if (dom.alUploadSoundBtn) dom.alUploadSoundBtn.addEventListener('click', handleUploadAlertSound);
  if (dom.alSoundSelect) dom.alSoundSelect.addEventListener('change', () => handleSelectAlertSound(dom.alSoundSelect.value));
  if (dom.alTestSoundBtn) dom.alTestSoundBtn.addEventListener('click', handleTestAlertSound);
  if (dom.alDeleteSoundBtn) dom.alDeleteSoundBtn.addEventListener('click', handleDeleteAlertSound);
  if (dom.alResetSoundBtn) dom.alResetSoundBtn.addEventListener('click', () => handleSelectAlertSound(''));
  if (dom.alClearQueueBtn) dom.alClearQueueBtn.addEventListener('click', handleClearAlertQueue);
  if (dom.alTestAllBtn) dom.alTestAllBtn.addEventListener('click', () => handleTriggerAlertTest({ streamId: 'all', defaultPreset: true }));
  if (dom.alRunCustomTestBtn) dom.alRunCustomTestBtn.addEventListener('click', () => handleTriggerAlertTest({ defaultPreset: false }));

  const alRulesTabs = document.getElementById('alRulesSubtabs');
  if (alRulesTabs) {
    const applyAlRulesView = (view) => {
      alRulesTabs.querySelectorAll('[data-al-rules-view]').forEach((b) => {
        const active = b.dataset.alRulesView === view;
        b.classList.toggle('active', active);
        b.setAttribute('aria-selected', active ? 'true' : 'false');
      });
      const libCard = document.getElementById('alGifLibraryCard');
      const rulesCard = document.getElementById('alChatRulesCard');
      if (libCard) libCard.style.display = (view === 'gifs' || view === 'both') ? '' : 'none';
      if (rulesCard) rulesCard.style.display = (view === 'rules' || view === 'both') ? '' : 'none';
    };
    alRulesTabs.addEventListener('click', (e) => {
      const btn = e.target.closest('[data-al-rules-view]');
      if (btn) applyAlRulesView(btn.dataset.alRulesView);
    });
    applyAlRulesView('gifs');
  }
  if (dom.alConnectManualBtn) dom.alConnectManualBtn.addEventListener('click', handleConnectManualChat);
  if (dom.alManualUserInput) {
    dom.alManualUserInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        handleConnectManualChat();
      }
    });
  }
  if (dom.alDirectGifUrlInput) {
    dom.alDirectGifUrlInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        dom.alImportUrlBtn?.click();
      }
    });
  }
  if (dom.alDisconnectManualBtn) dom.alDisconnectManualBtn.addEventListener('click', () => handleDisconnectManualChat('manual'));
  if (dom.alOverlayStreamSelect) dom.alOverlayStreamSelect.addEventListener('change', renderOverlayUrlAndPreview);
  if (dom.alOverlayMuteChk) dom.alOverlayMuteChk.addEventListener('change', renderOverlayUrlAndPreview);
  if (dom.alRulePoolMode) dom.alRulePoolMode.addEventListener('change', syncRulePoolModeUI);
  if (dom.alRuleSaveBtn) dom.alRuleSaveBtn.addEventListener('click', handleSaveAlertRule);
  if (dom.alRuleCancelBtn) dom.alRuleCancelBtn.addEventListener('click', handleResetRuleForm);

  if (dom.alCopyOverlayUrlBtn) {
    dom.alCopyOverlayUrlBtn.addEventListener('click', async () => {
      const url = dom.alOverlayUrlInput?.value || '';
      const fb = document.getElementById('alCopyOverlayFeedback');
      if (!url) return;
      let copied = false;
      try {
        if (window.isSecureContext && navigator.clipboard?.writeText) {
          await navigator.clipboard.writeText(url);
          copied = true;
        }
      } catch {}
      if (!copied) {
        try {
          dom.alOverlayUrlInput.focus();
          dom.alOverlayUrlInput.select();
          dom.alOverlayUrlInput.setSelectionRange?.(0, url.length);
          copied = Boolean(document.execCommand && document.execCommand('copy'));
        } catch {
          copied = false;
        }
      }
      if (copied) {
        if (fb) {
          fb.textContent = 'Enlace copiado al portapapeles. Pégalo en OBS → Fuente de navegador.';
          fb.style.display = 'block';
        }
        notify('Enlace para OBS copiado al portapapeles.');
      } else {
        dom.alOverlayUrlInput.focus();
        dom.alOverlayUrlInput.select();
        dom.alOverlayUrlInput.setSelectionRange?.(0, url.length);
        if (fb) {
          fb.textContent = 'Copia manual requerida: el navegador bloqueó el portapapeles en HTTP. Pulsa Ctrl+C sobre el enlace seleccionado.';
          fb.style.display = 'block';
        }
        notify('Copia manual requerida: pulsa Ctrl+C sobre el enlace seleccionado.', true);
      }
    });
  }

  if (dom.alListenersList) {
    dom.alListenersList.addEventListener('click', (e) => {
      const btn = e.target.closest('.btn-disconnect-listener');
      if (btn?.dataset.key) handleDisconnectManualChat(btn.dataset.key);
    });
  }

  if (dom.alGifsGrid) {
    dom.alGifsGrid.addEventListener('click', async (e) => {
      const btn = e.target.closest('button');
      if (!btn?.dataset.id) return;
      const gifId = btn.dataset.id;
      const gif = (state.alertsConfig?.gifs || []).find((g) => g.id === gifId);

      if (btn.classList.contains('btn-test-gif')) {
        handleTriggerAlertTest({ gifId, text: gif ? `Probando ${gif.name}` : '¡Prueba GIF!' });
      } else if (btn.classList.contains('btn-rename-gif')) {
        const nextName = prompt('Nuevo nombre para el GIF:', gif?.name || '');
        if (nextName === null || !nextName.trim()) return;
        try {
          await apiJson(`/api/alerts/gifs/${encodeURIComponent(gifId)}`, {
            method: 'PATCH',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ name: nextName.trim() })
          });
          await refreshAlertsState(false);
          notify('GIF renombrado.');
        } catch (err) {
          notify(err.message, true);
        }
      } else if (btn.classList.contains('btn-toggle-gif')) {
        try {
          await apiJson(`/api/alerts/gifs/${encodeURIComponent(gifId)}`, {
            method: 'PATCH',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ enabled: gif?.enabled === false })
          });
          await refreshAlertsState(false);
        } catch (err) {
          notify(err.message, true);
        }
      } else if (btn.classList.contains('btn-delete-gif')) {
        if (!confirm(`¿Eliminar el GIF "${gif?.name || gifId}"?`)) return;
        try {
          await apiJson(`/api/alerts/gifs/${encodeURIComponent(gifId)}`, { method: 'DELETE' });
          await refreshAlertsState(false);
          notify('GIF eliminado.');
        } catch (err) {
          notify(err.message, true);
        }
      }
    });
  }

  if (dom.alRulesList) {
    dom.alRulesList.addEventListener('click', async (e) => {
      const btn = e.target.closest('button');
      if (!btn?.dataset.id) return;
      const ruleId = btn.dataset.id;
      const rule = (state.alertsConfig?.rules || []).find((r) => r.id === ruleId);
      if (!rule) return;

      if (btn.classList.contains('btn-edit-rule')) {
        state.editingRuleId = ruleId;
        if (dom.alRuleName) dom.alRuleName.value = rule.name || '';
        if (dom.alRuleMatchType) dom.alRuleMatchType.value = rule.matchType || 'contains';
        if (dom.alRulePattern) dom.alRulePattern.value = rule.pattern || '';
        if (dom.alRulePoolMode) dom.alRulePoolMode.value = rule.poolMode || 'fixed';
        if (dom.alRuleGifSelect) dom.alRuleGifSelect.value = rule.gifId || '';
        if (dom.alRuleTemplate) dom.alRuleTemplate.value = rule.textTemplate || '@{user}: {text}';
        if (dom.alRuleDuration) dom.alRuleDuration.value = rule.durationSec || '';
        if (dom.alRulePriority) dom.alRulePriority.value = rule.priority ?? 10;
        if (dom.alRuleCooldown) {
          dom.alRuleCooldown.value = (rule.cooldownSec !== null && rule.cooldownSec !== undefined)
            ? String(rule.cooldownSec)
            : '';
        }
        syncRulePoolModeUI();
        if (dom.alRuleCancelBtn) dom.alRuleCancelBtn.style.display = 'inline-flex';
        if (dom.alRuleSaveBtn) dom.alRuleSaveBtn.textContent = 'Actualizar Regla';
        dom.alRulePattern?.focus();
      } else if (btn.classList.contains('btn-toggle-rule')) {
        try {
          await apiJson(`/api/alerts/rules/${encodeURIComponent(ruleId)}`, {
            method: 'PUT',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ ...rule, enabled: rule.enabled === false })
          });
          await refreshAlertsState(false);
        } catch (err) {
          notify(err.message, true);
        }
      } else if (btn.classList.contains('btn-delete-rule')) {
        if (!confirm(`¿Eliminar la regla "${rule.name || rule.pattern}"?`)) return;
        try {
          await apiJson(`/api/alerts/rules/${encodeURIComponent(ruleId)}`, { method: 'DELETE' });
          if (state.editingRuleId === ruleId) handleResetRuleForm();
          await refreshAlertsState(false);
          notify('Regla eliminada.');
        } catch (err) {
          notify(err.message, true);
        }
      }
    });
  }
}

// --- SSE Connection ---
function closeSSE() {
  if (state.sse) {
    state.sse.close();
    state.sse = null;
  }
  updateSsePill('closed');
}

let sseAuthCheckInFlight = false;
let sseLastAuthCheckAt = 0;

function connectSSE() {
  closeSSE();
  updateSsePill('reconnecting');
  const es = new EventSource('/api/stream/events');
  state.sse = es;

  es.onopen = () => {
    updateSsePill('open');
  };

  es.onerror = async () => {
    updateSsePill('reconnecting');
    const now = Date.now();
    if (sseAuthCheckInFlight || now - sseLastAuthCheckAt < 4000) return;
    sseAuthCheckInFlight = true;
    sseLastAuthCheckAt = now;
    try {
      const auth = await fetchAuthStatus();
      if (auth.pinEnabled && !auth.authenticated) {
        closeSSE();
        openPinLockModal('Sesión expirada o bloqueada. Ingresa tu PIN.');
      }
    } catch {} finally {
      sseAuthCheckInFlight = false;
    }
  };

  es.addEventListener('init', (ev) => {
    try {
      const payload = JSON.parse(ev.data);
      const validIds = new Set((payload.streams || []).map((s) => s.id));
      state.streams.clear();
      for (const sid of Array.from(state.logsByStream.keys())) {
        if (!validIds.has(sid)) state.logsByStream.delete(sid);
      }
      for (const sid of Array.from(state.openLogs)) {
        if (!validIds.has(sid)) state.openLogs.delete(sid);
      }
      for (const sid of Array.from(state.donationCapableStreams)) {
        if (!validIds.has(sid)) state.donationCapableStreams.delete(sid);
      }
      for (const s of payload.streams || []) {
        storeStreamSnapshot(s);
      }
      if (Array.isArray(payload.monitors)) {
        state.monitors = payload.monitors;
        renderMonitors();
      }
      renderStreams();
      if (payload.system) renderSystemMetrics(payload.system);
      if (payload.alertsStatus) {
        state.alertsStatus = payload.alertsStatus;
        renderAlertsListeners();
        window.Projecto9xRoblox?.applyAlertsStatus(payload.alertsStatus);
      }
      if (payload.growth && window.Projecto9xGrowth) {
        window.Projecto9xGrowth.applySnapshot(payload.growth);
      }
      if (window.Projecto9xPro) {
        window.Projecto9xPro.applyBootstrap(payload);
      }
      if (payload.robloxState && window.Projecto9xRoblox) {
        window.Projecto9xRoblox.applySnapshot(payload.robloxState);
      }
      if (payload.robloxIngest && window.Projecto9xRoblox) {
        window.Projecto9xRoblox.applyIngestStatus(payload.robloxIngest);
      }
      if (window.Projecto9xRoblox) {
        window.Projecto9xRoblox.applyStreams(payload.streams || []);
      }
      if (payload.kidsShorts && window.Projecto9xKidsShorts) {
        window.Projecto9xKidsShorts.applySnapshot(payload.kidsShorts);
      }
      if (payload.facebook && window.Projecto9xFacebook) {
        window.Projecto9xFacebook.applySnapshot(payload.facebook);
      }
      if (payload.safety && window.Projecto9xSafety) {
        window.Projecto9xSafety.applySnapshot(payload.safety);
      }
      window.Projecto9xHub?.updateData({
        growth: payload.growth,
        analytics: payload.analytics,
        kidsShorts: payload.kidsShorts,
        facebook: payload.facebook
      });
    } catch {}
  });

  es.addEventListener('kids_shorts_state', (ev) => {
    try {
      window.Projecto9xKidsShorts?.applySnapshot(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('kids_shorts_log', (ev) => {
    try {
      window.Projecto9xKidsShorts?.appendLog(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('remotion_studio_state', (ev) => {
    try {
      window.Projecto9xKidsShorts?.applyRemotionState?.(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('facebook_state', (ev) => {
    try {
      window.Projecto9xFacebook?.applySnapshot(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('safety_updated', (ev) => {
    try {
      window.Projecto9xSafety?.applySnapshot(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('safety_alert', (ev) => {
    try {
      window.Projecto9xSafety?.handleAlert(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('roblox_state', (ev) => {
    try {
      if (window.Projecto9xRoblox) {
        window.Projecto9xRoblox.applySnapshot(JSON.parse(ev.data));
      }
    } catch {}
  });

  es.addEventListener('roblox_ingest', (ev) => {
    try {
      if (window.Projecto9xRoblox) {
        window.Projecto9xRoblox.applyIngestStatus(JSON.parse(ev.data));
      }
    } catch {}
  });

  es.addEventListener('growth_state', (ev) => {
    try {
      if (window.Projecto9xGrowth) {
        window.Projecto9xGrowth.applySnapshot(JSON.parse(ev.data));
      }
    } catch {}
  });

  es.addEventListener('growth_clip_job', (ev) => {
    try {
      if (window.Projecto9xGrowth) {
        window.Projecto9xGrowth.applyJobUpdate(JSON.parse(ev.data));
      }
    } catch {}
  });

  es.addEventListener('growth_activity', (ev) => {
    try {
      if (window.Projecto9xGrowth?.applyActivityLog) {
        window.Projecto9xGrowth.applyActivityLog(JSON.parse(ev.data));
      }
    } catch {}
  });

  es.addEventListener('warmup_state', (ev) => {
    try {
      const wu = JSON.parse(ev.data);
      window.Projecto9xWarmup?.applySnapshot?.(wu);
      window.Projecto9xHub?.updateData?.({ warmup: wu });
    } catch {}
  });

  es.addEventListener('warmup_activity', (ev) => {
    try {
      window.Projecto9xWarmup?.applyActivityLog?.(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('analytics_updated', (ev) => {
    try {
      const an = JSON.parse(ev.data);
      window.Projecto9xPro?.applyAnalytics?.(an);
      window.Projecto9xHub?.updateData?.({ analytics: an });
    } catch {}
  });

  es.addEventListener('schedules_updated', (ev) => {
    try {
      window.Projecto9xPro?.applySchedules?.(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('tts_state', (ev) => {
    try {
      window.Projecto9xPro?.applyTtsState?.(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('tts_speak', (ev) => {
    try {
      window.Projecto9xPro?.applyTtsSpeak?.(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('vpn_watchdog', (ev) => {
    try {
      window.Projecto9xPro?.applyVpnWatchdog?.(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('stream_status', (ev) => {
    try {
      const s = JSON.parse(ev.data);
      storeStreamSnapshot(s);
      renderStreams();
      window.Projecto9xRoblox?.applyStreams(Array.from(state.streams.values()));
      window.Projecto9xHub?.refresh();
    } catch {}
  });

  es.addEventListener('stream_stats', (ev) => {
    try {
      const { id, stats, monetization } = JSON.parse(ev.data);
      updateStreamStatsInPlace(id, stats, monetization || null);
    } catch {}
  });

  es.addEventListener('stream_log', (ev) => {
    try {
      appendStreamLog(JSON.parse(ev.data));
    } catch {}
  });

  es.addEventListener('stream_removed', (ev) => {
    try {
      const { id } = JSON.parse(ev.data);
      state.streams.delete(id);
      state.logsByStream.delete(id);
      state.openLogs.delete(id);
      state.donationCapableStreams.delete(id);
      renderStreams();
    } catch {}
  });

  es.addEventListener('monitors', (ev) => {
    try {
      const monitors = JSON.parse(ev.data);
      if (Array.isArray(monitors)) {
        state.monitors = monitors;
        renderMonitors();
      }
    } catch {}
  });

  es.addEventListener('system', (ev) => {
    try {
      const sys = JSON.parse(ev.data);
      renderSystemMetrics(sys);
      if (sys?.vpn) window.Projecto9xHub?.updateData({ vpn: sys.vpn });
    } catch {}
  });
  es.addEventListener('vpn_status', (ev) => {
    try {
      const vpnData = JSON.parse(ev.data);
      renderVpnState(vpnData);
      window.Projecto9xHub?.updateData({ vpn: vpnData });
    } catch {}
  });
  es.addEventListener('alerts_config', (ev) => {
    try {
      state.alertsConfig = JSON.parse(ev.data);
      renderAlertsSection(false);
      updateLayoutPreview();
    } catch {}
  });
  es.addEventListener('alerts_status', (ev) => {
    try {
      state.alertsStatus = JSON.parse(ev.data);
      renderAlertsListeners();
      window.Projecto9xRoblox?.applyAlertsStatus(state.alertsStatus);
    } catch {}
  });
  es.addEventListener('alert_trigger', (ev) => {
    try {
      const a = JSON.parse(ev.data);
      state.alertsStatus = state.alertsStatus || {};
      state.alertsStatus.active = { ...(state.alertsStatus.active || {}), [a.streamId || 'preview']: a };
      renderAlertsActiveStatus();
    } catch {}
  });
  es.addEventListener('alert_clear', (ev) => {
    try {
      const p = JSON.parse(ev.data);
      if (state.alertsStatus?.active && p?.streamId) {
        delete state.alertsStatus.active[p.streamId];
      }
      renderAlertsActiveStatus();
    } catch {}
  });
  es.addEventListener('alerts_chat', (ev) => {
    try {
      const item = JSON.parse(ev.data);
      state.alertsChatFeed.push(item);
      if (state.alertsChatFeed.length > 30) state.alertsChatFeed.shift();
      renderAlertsChatFeed();
    } catch {}
  });
}

// --- Discovery & Radar TikTok Live ---
function formatViewers(count) {
  const n = Number(count) || 0;
  if (n >= 1000000) return `${(n / 1000000).toFixed(1)}M`;
  if (n >= 1000) return `${(n / 1000).toFixed(1)}K`;
  return String(n);
}

function safeHttpImg(url) {
  const text = String(url || '').trim();
  return /^https?:\/\//i.test(text) ? text : '';
}

function setDiscoverBanner(message, type = 'info') {
  if (!dom.discoverStatusBanner) return;
  if (!message) {
    dom.discoverStatusBanner.style.display = 'none';
    dom.discoverStatusBanner.textContent = '';
    return;
  }
  dom.discoverStatusBanner.className = `discover-banner ${type}`;
  dom.discoverStatusBanner.textContent = message;
  dom.discoverStatusBanner.style.display = 'block';
}

function isInRadar(handle) {
  const clean = String(handle || '').toLowerCase();
  return state.radar.some((r) => String(r.handle || '').toLowerCase() === clean);
}

function syncRadarList(rawRadar) {
  const prevMap = new Map();
  for (const r of state.radar || []) {
    prevMap.set(String(r.handle || '').toLowerCase(), r);
  }
  for (const d of state.discover.items || []) {
    const k = String(d.handle || '').toLowerCase();
    if (k && !prevMap.has(k)) prevMap.set(k, d);
  }
  state.radar = (rawRadar || []).map((entry) => {
    const k = String(entry.handle || '').toLowerCase();
    const prev = prevMap.get(k);
    return prev ? { ...prev, ...entry } : entry;
  });
}

function formatYouTubeHandle(raw) {
  const s = String(raw || '').trim();
  if (!s) return '';
  if (s.startsWith('@') || s.startsWith('UC')) return s;
  return `@${s}`;
}

function getChosenDestinationAccount() {
  const pool = getFilteredAccountsForActivePlatform();
  const chosenId = dom.discoverTargetAccountSelect?.value || dom.accountSelect?.value || '';
  return pool.find((a) => a.id === chosenId) || pool[0] || null;
}

function renderRadarList() {
  if (dom.radarCount) dom.radarCount.textContent = String(state.radar.length);
  if (!dom.radarList) return;

  if (state.radar.length === 0) {
    dom.radarList.innerHTML = '<div class="empty-state-box">No sigues canales de YouTube aún. Agrega un @canal arriba o pulsa Seguir en cualquier resultado.</div>';
    return;
  }

  dom.radarList.innerHTML = state.radar.map((item) => {
    const rawHandle = String(item.handle || '');
    const displayHandle = esc(formatYouTubeHandle(rawHandle));
    const channelLiveUrl = esc(item.channel_live_url || item.channelUrl || `https://www.youtube.com/${formatYouTubeHandle(rawHandle)}/live`);
    const watchUrl = esc(item.is_live && item.live_url ? item.live_url : channelLiveUrl);
    const title = esc(item.title || item.channel_name || 'Canal de YouTube');
    const note = String(item.note ?? item.notes ?? '').trim();
    const isEditing = state.editingRadarHandle === rawHandle;
    const isLive = Boolean(item.is_live);
    const badge = item.checkError ? '<span class="radar-badge-off">Error de consulta</span>' : isLive
      ? `<span class="radar-badge-live">EN VIVO • ${formatViewers(item.viewers)}</span>`
      : `<span class="radar-badge-off">${state.discover.radarLoadedOnce ? 'Offline' : 'Sin comprobar'}</span>`;

    return `
      <div class="radar-item ${isLive ? 'is-live' : ''}">
        <div class="radar-item-head">
          <a class="radar-handle radar-link" href="${channelLiveUrl}" target="_blank" rel="noopener">${displayHandle}</a>
          ${badge}
        </div>
        <small class="hint" title="${title}">${title}</small>
        ${item.checkError ? `<div class="hint">${esc(item.checkError)}</div>` : ''}
        ${isEditing ? `
          <div class="radar-note-editor" style="display:flex;gap:6px;margin-top:4px;">
            <input type="text" class="radar-edit-note-input" value="${esc(note)}" placeholder="Nota corta..." maxlength="80" style="flex:1;" />
            <button type="button" class="btn btn-sm btn-accent-sm" data-action="save-note" data-handle="${esc(rawHandle)}" title="Guardar nota" aria-label="Guardar nota">${uiIcon('save')}</button>
            <button type="button" class="btn btn-sm btn-neutral-sm" data-action="cancel-note" title="Cancelar" aria-label="Cancelar">${uiIcon('x')}</button>
          </div>
        ` : (note ? `<div class="radar-note-line">${esc(note)}</div>` : '')}
        <div class="discover-actions">
          <button type="button" class="btn btn-sm btn-accent-sm" data-action="restream" data-url="${watchUrl}" data-monitor-url="${channelLiveUrl}" data-title="${esc(item.title || '')}" data-handle="${esc(rawHandle)}" data-name="${esc(item.channel_name || rawHandle)}">${uiIcon('play')} Retransmitir</button>
          <button type="button" class="btn btn-sm btn-neutral-sm" data-action="monitor" data-monitor-url="${channelLiveUrl}" data-handle="${esc(rawHandle)}" data-name="${esc(item.channel_name || rawHandle)}">Vigilar 24/7</button>
          <button type="button" class="btn btn-sm btn-neutral-sm" data-action="edit-note" data-handle="${esc(rawHandle)}" title="Editar nota" aria-label="Editar nota">${uiIcon('edit')}</button>
          <button type="button" class="btn btn-sm btn-danger-sm" data-action="unfollow" data-handle="${esc(rawHandle)}" title="Quitar del Radar" aria-label="Quitar del Radar">${uiIcon('trash')}</button>
        </div>
      </div>
    `;
  }).join('');
}

function renderDiscoverResults() {
  if (!dom.discoverResultsGrid) return;
  const items = state.discover.items || [];

  if (items.length === 0) {
    if (state.discover.searchError) {
      dom.discoverResultsGrid.innerHTML = '<div class="empty-state-box">Resultados no disponibles. Revisa el aviso e inténtalo de nuevo.</div>';
      return;
    }
    dom.discoverResultsGrid.innerHTML = '<div class="empty-state-box">No se encontraron transmisiones en vivo en YouTube con ese filtro. Prueba otra categoría o @canal.</div>';
    return;
  }

  dom.discoverResultsGrid.innerHTML = items.map((item) => {
    const rawHandle = String(item.handle || '');
    const displayHandle = esc(formatYouTubeHandle(rawHandle));
    const channelName = esc(item.channel_name || displayHandle);
    const title = esc(item.title || 'Transmisión en vivo de YouTube');
    const watchUrl = esc(item.live_url || item.channel_live_url || '');
    const channelLiveUrl = esc(item.channel_live_url || item.live_url || '');
    const coverSrc = safeHttpImg(item.cover);
    const avatarSrc = safeHttpImg(item.avatar);
    const followed = isInRadar(rawHandle);

    const statusPill = item.is_live
      ? `<span class="discover-viewers-pill">EN VIVO • ${formatViewers(item.viewers)}</span>`
      : `<span class="discover-viewers-pill" style="background: rgba(100,116,139,0.9);">Offline</span>`;

    return `
      <article class="discover-card">
        <div class="discover-thumb-wrap">
          ${coverSrc ? `<img class="discover-thumb" src="${esc(coverSrc)}" referrerpolicy="no-referrer" alt="${displayHandle}" onerror="this.style.display='none'" />` : ''}
          ${statusPill}
          <span class="discover-aspect-pill">YouTube Live</span>
        </div>
        <div class="discover-card-body">
          <div class="discover-creator-row">
            ${avatarSrc ? `<img class="discover-avatar" src="${esc(avatarSrc)}" referrerpolicy="no-referrer" alt="" onerror="this.style.display='none'" />` : ''}
            <div class="discover-creator-meta">
              <strong>${channelName}</strong>
              <small>${displayHandle}</small>
            </div>
          </div>
          <div class="discover-title" title="${title}">${title}</div>
          <div class="discover-actions">
            <button type="button" class="btn btn-sm btn-accent-sm" data-action="restream" data-url="${watchUrl}" data-monitor-url="${channelLiveUrl}" data-title="${esc(item.title || '')}" data-handle="${esc(rawHandle)}" data-name="${channelName}">${uiIcon('play')} Retransmitir</button>
            <button type="button" class="btn btn-sm btn-neutral-sm" data-action="monitor" data-monitor-url="${channelLiveUrl}" data-handle="${esc(rawHandle)}" data-name="${channelName}">24/7</button>
            <button type="button" class="btn btn-sm ${followed ? 'btn-neutral-sm' : 'btn-accent-sm'}" data-action="${followed ? 'unfollow' : 'follow'}" data-handle="${esc(rawHandle)}" data-monitor-url="${channelLiveUrl}" data-title="${esc(item.title || '')}">${followed ? 'Siguiendo' : 'Seguir'}</button>
          </div>
        </div>
      </article>
    `;
  }).join('');
}

async function handleDiscoverSearch(forceRefresh = false, overrideKeyword = '') {
  const kw = String(overrideKeyword || dom.discoverKeyword?.value || state.discover.lastKeyword || '').trim();
  if (!kw) {
    notify('Escribe una palabra clave o elige una categoría de YouTube.', true);
    return;
  }
  const minViewers = Number(dom.discoverMinViewers?.value) || 0;
  state.discover.lastKeyword = kw;
  state.discover.lastMinViewers = minViewers;
  state.discover.lastMode = 'search';

  if (dom.discoverSearchBtn) dom.discoverSearchBtn.disabled = true;
  if (dom.discoverRefreshBtn) dom.discoverRefreshBtn.disabled = true;
  setDiscoverBanner(`Buscando directos en YouTube para "${kw}"...`, 'info');

  try {
    const qs = new URLSearchParams({
      q: kw,
      limit: '18',
      minViewers: String(minViewers)
    });
    if (forceRefresh) qs.set('refresh', '1');

    const data = await apiJson(`/api/discovery/search?${qs.toString()}`);
    state.discover.items = Array.isArray(data.items) ? data.items : [];
    state.discover.searchError = !data.success || data.blocked;
    if (state.discover.searchError) {
      setDiscoverBanner(data.error || 'Falló la consulta a YouTube.', 'warn');
    } else {
      setDiscoverBanner(state.discover.items.length ? '' : 'No se encontraron directos con estos filtros.', 'info');
    }
    if (dom.discoverResultsTitle) {
      dom.discoverResultsTitle.textContent = `YouTube Live: "${kw}" (${state.discover.items.length})`;
    }
    if (dom.discoverCacheHint) {
      dom.discoverCacheHint.textContent = !data.success || data.blocked ? 'Consulta fallida' : data.cached
        ? `Caché local (hace ${data.cacheAgeSec || 0}s)`
        : 'Actualizado en tiempo real';
    }
    renderDiscoverResults();
  } catch (err) {
    state.discover.items = [];
    state.discover.searchError = true;
    renderDiscoverResults();
    setDiscoverBanner(`Error al buscar directos: ${err.message}`, 'warn');
  } finally {
    if (dom.discoverSearchBtn) dom.discoverSearchBtn.disabled = false;
    if (dom.discoverRefreshBtn) dom.discoverRefreshBtn.disabled = false;
  }
}

async function handleDiscoverLookup(overrideTarget = '') {
  const raw = String(overrideTarget || dom.discoverKeyword?.value || '').trim();
  if (!raw) {
    notify('Escribe un @canal o URL de YouTube en el buscador.', true);
    return;
  }
  if (dom.discoverLookupBtn) dom.discoverLookupBtn.disabled = true;
  setDiscoverBanner(`Consultando canal de YouTube "${raw}"...`, 'info');

  try {
    const data = await apiJson(`/api/discovery/lookup?target=${encodeURIComponent(raw)}&refresh=1`);
    if (data.blocked) {
      setDiscoverBanner(data.error || 'Verificación temporal de YouTube.', 'warn');
    } else if (!data.success && data.error) {
      setDiscoverBanner(data.error, 'warn');
    } else {
      setDiscoverBanner('');
    }

    state.discover.searchError = !data.success || data.blocked;
    state.discover.items = data.handle ? [data] : [];
    state.discover.lastMode = 'lookup';
    state.discover.lastLookupTarget = raw;
    if (dom.discoverResultsTitle) {
      dom.discoverResultsTitle.textContent = data.handle ? `Canal: ${formatYouTubeHandle(data.handle)}` : 'Consulta de Canal';
    }
    if (dom.discoverCacheHint) {
      dom.discoverCacheHint.textContent = data.is_live ? 'Transmitiendo en YouTube ahora' : 'Offline en este momento';
    }
    renderDiscoverResults();
  } catch (err) {
    state.discover.items = [];
    state.discover.searchError = true;
    renderDiscoverResults();
    setDiscoverBanner(`Error al consultar el canal: ${err.message}`, 'warn');
  } finally {
    if (dom.discoverLookupBtn) dom.discoverLookupBtn.disabled = false;
  }
}

async function loadRadarStatus(forceRefresh = false) {
  if (dom.radarCheckBtn) dom.radarCheckBtn.disabled = true;
  try {
    const qs = forceRefresh ? '?refresh=1' : '';
    const data = await apiJson(`/api/discovery/radar${qs}`);
    state.discover.radarLoadedOnce = true;
    if (Array.isArray(data.creators)) {
      const liveByHandle = new Map((data.items || []).map((item) => [item.channelHandle, item]));
      state.radar = data.creators.map((creator) => {
        const live = liveByHandle.get(creator.handle);
        return {
          ...creator,
          is_live: Boolean(live),
          title: live?.title,
          live_url: live?.url,
          viewers: live?.viewers,
          checkError: data.channelErrors?.[creator.handle]
        };
      });
    }
    renderRadarList();
    renderDiscoverResults();
  } catch (err) {
    notify(err.message, true);
  } finally {
    if (dom.radarCheckBtn) dom.radarCheckBtn.disabled = false;
  }
}

async function handleAddRadarCreator() {
  const handle = String(dom.radarHandleInput?.value || '').trim();
  const note = String(dom.radarNoteInput?.value || '').trim();
  if (!handle) {
    notify('Escribe un @canal o URL de YouTube.', true);
    return;
  }
  if (dom.radarAddBtn) dom.radarAddBtn.disabled = true;
  try {
    const data = await apiJson('/api/discovery/radar', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ handle, note })
    });
    if (Array.isArray(data.radar)) {
      syncRadarList(data.radar);
    }
    if (dom.radarHandleInput) dom.radarHandleInput.value = '';
    if (dom.radarNoteInput) dom.radarNoteInput.value = '';
    renderRadarList();
    renderDiscoverResults();
    notify(`${formatYouTubeHandle(data.entry?.handle || handle)} agregado al Radar.`);
  } catch (err) {
    notify(err.message, true);
  } finally {
    if (dom.radarAddBtn) dom.radarAddBtn.disabled = false;
  }
}

async function handleDiscoverCardAction(e) {
  const btn = e.target.closest('button[data-action]');
  if (!btn) return;
  const action = btn.dataset.action;
  const handle = btn.dataset.handle || '';
  const name = btn.dataset.name || formatYouTubeHandle(handle);
  const watchUrl = btn.dataset.url || '';
  const monitorUrl = btn.dataset.monitorUrl || watchUrl;
  const title = btn.dataset.title || '';

  if (action === 'restream' && (watchUrl || monitorUrl)) {
    const destAcc = getChosenDestinationAccount();
    switchTab('streams');
    if (destAcc && dom.accountSelect) {
      dom.accountSelect.value = destAcc.id;
      syncSelectedAccountUI();
    }
    if (dom.sourceUrl) {
      dom.sourceUrl.value = watchUrl || monitorUrl;
      dom.sourceUrl.focus();
    }
    if (dom.modeSelect) {
      dom.modeSelect.value = destAcc?.platform === 'tiktok' ? 'vertical_blur' : 'copy';
    }
    if (dom.tiktokTitle && destAcc?.platform === 'tiktok' && title) {
      dom.tiktokTitle.value = title.slice(0, 80);
    }
    syncDonationFormFields();
    window.scrollTo({ top: 0, behavior: 'smooth' });
    const destLabel = destAcc ? `${destAcc.name} (${destAcc.platform.toUpperCase()})` : 'tu cuenta destino';
    if (/(free\s*robux|robux\s*giveaway|\bgiveaway\b|\bsorteo\b|free\s*coins|monedas\s*gratis)/i.test(title)) {
      notify('⚠️ El título original menciona sorteos/giveaway/Robux gratis. Cámbialo antes de iniciar para evitar infracciones en TikTok.', true);
    } else {
      notify(`Directo de YouTube cargado hacia ${destLabel}.`);
    }
    return;
  }

  if (action === 'monitor' && (monitorUrl || watchUrl)) {
    const destAcc = getChosenDestinationAccount();
    switchTab('monitors');
    if (destAcc && dom.monAccountSelect) {
      dom.monAccountSelect.value = destAcc.id;
    }
    if (dom.monChannelUrl) dom.monChannelUrl.value = monitorUrl || watchUrl;
    if (dom.monName && (name || handle)) dom.monName.value = name || formatYouTubeHandle(handle);
    if (dom.monMode) {
      dom.monMode.value = destAcc?.platform === 'tiktok' ? 'vertical_blur' : 'copy';
    }
    syncMonitorDonationFields();
    updateAlertsGlobalHints();
    if (dom.monAccountSelect) dom.monAccountSelect.focus();
    window.scrollTo({ top: 0, behavior: 'smooth' });
    notify(`Canal ${formatYouTubeHandle(handle)} cargado en Auto-Restreamer 24/7.`);
    return;
  }

  if (action === 'edit-note' && handle) {
    state.editingRadarHandle = state.editingRadarHandle === handle ? null : handle;
    renderRadarList();
    dom.radarList?.querySelector('.radar-edit-note-input')?.focus();
    return;
  }

  if (action === 'cancel-note') {
    state.editingRadarHandle = null;
    renderRadarList();
    return;
  }

  if (action === 'save-note' && handle) {
    const editor = btn.closest('.radar-note-editor');
    const note = editor?.querySelector('.radar-edit-note-input')?.value || '';
    btn.disabled = true;
    try {
      const data = await apiJson(`/api/discovery/radar/${encodeURIComponent(handle)}`, {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ note })
      });
      state.editingRadarHandle = null;
      if (Array.isArray(data.radar)) syncRadarList(data.radar);
      renderRadarList();
      notify('Nota actualizada.');
    } catch (err) {
      notify(err.message, true);
      btn.disabled = false;
    }
    return;
  }

  if (action === 'follow' && (handle || monitorUrl)) {
    btn.disabled = true;
    try {
      const data = await apiJson('/api/discovery/radar', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ handle: monitorUrl || handle, note: title.slice(0, 60) })
      });
      if (Array.isArray(data.radar)) syncRadarList(data.radar);
      renderRadarList();
      renderDiscoverResults();
      notify(`${formatYouTubeHandle(handle)} guardado en tu Radar.`);
    } catch (err) {
      notify(err.message, true);
      btn.disabled = false;
    }
    return;
  }

  if (action === 'unfollow' && handle) {
    btn.disabled = true;
    try {
      const data = await apiJson(`/api/discovery/radar/${encodeURIComponent(handle)}`, {
        method: 'DELETE'
      });
      if (Array.isArray(data.radar)) syncRadarList(data.radar);
      renderRadarList();
      renderDiscoverResults();
      notify(`${formatYouTubeHandle(handle)} eliminado del Radar.`);
    } catch (err) {
      notify(err.message, true);
      btn.disabled = false;
    }
  }
}

// --- Bootstrap ---
async function loadBootstrap() {
  const data = await apiJson('/api/bootstrap');
  document.documentElement.dataset.backend = /-rust$/i.test(data.version || '') ? 'rust' : 'legacy';
  document.documentElement.dataset.shortsPublishing = data.kidsShorts?.publishingAvailable ? 'ready' : 'offline';
  document.documentElement.dataset.reelsPublishing = data.facebook?.publishingAvailable ? 'ready' : 'offline';


  state.presets = data.presets || {};
  state.qualityProfiles = data.qualityProfiles || {};
  state.donationStyles = data.donationStyles || [];
  state.tiktokTopics = data.tiktokTopics || [];
  state.danceStyles = data.danceStyles || [];
  state.accounts = data.accounts || [];
  state.monitors = data.monitors || [];
  state.radar = data.radar || [];
  state.alertsConfig = data.alertsConfig || null;
  state.alertsStatus = data.alertsStatus || null;
  state.alertSounds = data.alertSounds || [];
  state.danceMusic = Array.isArray(data.danceMusic) ? data.danceMusic : [];
  state.overlayKey = data.overlayKey || '';
  state.alertsChatFeed = Array.isArray(data.alertsStatus?.recentChats) ? [...data.alertsStatus.recentChats] : [];
  state.discover.radarLoadedOnce = false;

  state.streams.clear();
  for (const s of data.streams || []) {
    storeStreamSnapshot(s);
  }

  populateSelectOptions();

  const last = data.lastConfig || {};
  const don = data.donationDefaults || {};

  if (last.sourceUrl) dom.sourceUrl.value = last.sourceUrl;
  if (last.tiktokTitle) dom.tiktokTitle.value = last.tiktokTitle;
  if (last.topicId && dom.tiktokTopic) dom.tiktokTopic.value = String(last.topicId);
  if (last.mode) dom.modeSelect.value = last.mode;
  if (last.quality) dom.qualitySelect.value = last.quality;
  if (last.encoder && dom.encoderSelect) dom.encoderSelect.value = last.encoder;
  if (dom.streamUseVpn && (last.useVpn !== undefined || last.use_vpn !== undefined)) {
    dom.streamUseVpn.value = formatUseVpnValue(last.useVpn ?? last.use_vpn);
  }
  if (last.alerts && typeof last.alerts.enabled === 'boolean' && dom.streamAlertsEnabled) {
    dom.streamAlertsEnabled.checked = last.alerts.enabled;
  }
  if (last.alertsTarget !== undefined && dom.streamAlertsTarget) {
    dom.streamAlertsTarget.value = last.alertsTarget;
  }
  if (last.autoReconnect === false) dom.autoReconnect.checked = false;
  else if (typeof last.autoReconnect === 'boolean') dom.autoReconnect.checked = last.autoReconnect;
  if (last.reconnectDelay) dom.reconnectDelay.value = last.reconnectDelay;
  if (dom.antiRestrictionChk && typeof last.antiRestriction === 'boolean') {
    dom.antiRestrictionChk.checked = last.antiRestriction;
  }
  if (last.danceParty && typeof last.danceParty === 'object') {
    if (dom.dpStyleSelect && last.danceParty.style) dom.dpStyleSelect.value = last.danceParty.style;
    if (dom.dpGoalCoins && last.danceParty.goalCoins) dom.dpGoalCoins.value = last.danceParty.goalCoins;
    if (dom.dpLangSelect && last.danceParty.lang) dom.dpLangSelect.value = last.danceParty.lang;
    if (dom.dpGiftHudSelect && last.danceParty.giftHudMode) dom.dpGiftHudSelect.value = last.danceParty.giftHudMode;
    if (dom.dpGiftHudPos && last.danceParty.giftHudPos) dom.dpGiftHudPos.value = last.danceParty.giftHudPos;
    if (dom.dpGiftHudTitle && last.danceParty.giftHudTitle !== undefined) dom.dpGiftHudTitle.value = last.danceParty.giftHudTitle;
    if (last.danceParty.giftLabels) setGiftLabelsToForm(last.danceParty.giftLabels);
    if (dom.dpTeamA && last.danceParty.teamA !== undefined) dom.dpTeamA.value = last.danceParty.teamA;
    if (dom.dpTeamB && last.danceParty.teamB !== undefined) dom.dpTeamB.value = last.danceParty.teamB;
    if (dom.dpAmbientBots && typeof last.danceParty.ambientBots === 'boolean') {
      dom.dpAmbientBots.checked = last.danceParty.ambientBots;
    }
    if (dom.dpSfxEnabled && typeof last.danceParty.sfxEnabled === 'boolean') {
      dom.dpSfxEnabled.checked = last.danceParty.sfxEnabled;
    }
    if (dom.dpNativeGiftGoal && typeof last.danceParty.nativeGiftGoal === 'boolean') {
      dom.dpNativeGiftGoal.checked = last.danceParty.nativeGiftGoal;
    }
    if (dom.dpNativeGoalDesc && last.danceParty.nativeGoalDesc !== undefined) {
      dom.dpNativeGoalDesc.value = last.danceParty.nativeGoalDesc;
    }
    if (last.danceParty.nativeGoalTargets) {
      if (dom.dpGoalTarget_rose && last.danceParty.nativeGoalTargets.rose) dom.dpGoalTarget_rose.value = last.danceParty.nativeGoalTargets.rose;
      if (dom.dpGoalTarget_finger_heart && last.danceParty.nativeGoalTargets.finger_heart) dom.dpGoalTarget_finger_heart.value = last.danceParty.nativeGoalTargets.finger_heart;
      if (dom.dpGoalTarget_doughnut && last.danceParty.nativeGoalTargets.doughnut) dom.dpGoalTarget_doughnut.value = last.danceParty.nativeGoalTargets.doughnut;
    }
  }
  if (last.liveGoal && typeof last.liveGoal === 'object') {
    if (dom.rsNativeGiftGoal && typeof last.liveGoal.enabled === 'boolean') {
      dom.rsNativeGiftGoal.checked = last.liveGoal.enabled;
    }
    if (dom.rsNativeGoalDesc && last.liveGoal.description !== undefined) {
      dom.rsNativeGoalDesc.value = last.liveGoal.description;
    }
    if (last.liveGoal.targets) {
      if (dom.rsGoalTarget_rose && last.liveGoal.targets.rose) dom.rsGoalTarget_rose.value = last.liveGoal.targets.rose;
      if (dom.rsGoalTarget_finger_heart && last.liveGoal.targets.finger_heart) dom.rsGoalTarget_finger_heart.value = last.liveGoal.targets.finger_heart;
      if (dom.rsGoalTarget_doughnut && last.liveGoal.targets.doughnut) dom.rsGoalTarget_doughnut.value = last.liveGoal.targets.doughnut;
    }
  }
  syncWar3dVisualSelectors();
  renderDanceMusicSelect(last.danceParty?.musicTrack || '');
  checkLivePolicyGuard();

  if (typeof don.enabled === 'boolean') dom.donEnabled.checked = don.enabled;
  if (don.text !== undefined) dom.donText.value = don.text;
  if (don.position) dom.donPosition.value = don.position;
  if (don.style && dom.donStyle) dom.donStyle.value = don.style;
  if (don.displayMode) dom.donDisplayMode.value = don.displayMode;
  if (don.rotateSec && dom.donRotateSec) dom.donRotateSec.value = don.rotateSec;
  if (don.intervalSec) dom.donInterval.value = don.intervalSec;
  if (don.durationSec) dom.donDuration.value = don.durationSec;

  if (typeof don.enabled === 'boolean' && dom.monDonEnabled) dom.monDonEnabled.checked = don.enabled;
  if (don.text !== undefined && dom.monDonText && !dom.monDonText.value) dom.monDonText.value = don.text;
  if (don.position && dom.monDonPosition) dom.monDonPosition.value = don.position;
  if (don.style && dom.monDonStyle) dom.monDonStyle.value = don.style;
  if (don.displayMode && dom.monDonDisplayMode) dom.monDonDisplayMode.value = don.displayMode;
  if (don.rotateSec && dom.monDonRotateSec) dom.monDonRotateSec.value = don.rotateSec;
  if (don.intervalSec && dom.monDonInterval) dom.monDonInterval.value = don.intervalSec;
  if (don.durationSec && dom.monDonDuration) dom.monDonDuration.value = don.durationSec;

  syncAccountFormFields();
  syncDonationFormFields();
  syncMonitorDonationFields();
  syncRulePoolModeUI();
  renderAccounts();
  renderAccountSelect();
  renderMonitors();
  renderRadarList();
  renderDiscoverResults();
  renderAlertsSection(true);
  updateLayoutPreview();

  if (last.accountId && state.accounts.some((a) => a.id === last.accountId)) {
    dom.accountSelect.value = last.accountId;
    syncSelectedAccountUI();
  }

  renderStreams();
  initVpnControls();
  renderSystemMetrics(data.system);
  if (data.vpn) renderVpnState(data.vpn);
  if (window.Projecto9xGrowth) {
    window.Projecto9xGrowth.init({
      apiJson,
      notify,
      getAccounts: () => state.accounts,
      getDonationStyles: () => state.donationStyles
    });
    if (data.growth) {
      window.Projecto9xGrowth.applySnapshot(data.growth);
    }
  }
  if (window.Projecto9xPro) {
    window.Projecto9xPro.init({
      apiJson,
      notify,
      getAccounts: () => getStreamableAccounts(),
      switchTab,
      onAccountsRefreshed: (accs) => {
        if (Array.isArray(accs)) {
          state.accounts = accs;
          renderAccounts();
          renderAccountSelect();
        }
      }
    });
    window.Projecto9xPro.applyBootstrap(data);
  }
  if (window.Projecto9xRoblox) {
    window.Projecto9xRoblox.init({
      apiJson,
      notify,
      getAccounts: () => getStreamableAccounts(),
      getStreams: () => Array.from(state.streams.values()),
      getDanceMusic: () => state.danceMusic,
      setDanceMusic: (tracks) => {
        if (Array.isArray(tracks)) {
          state.danceMusic = tracks;
          renderDanceMusicSelect();
        }
      }
    });
    if (data.robloxKey) window.Projecto9xRoblox.setBridgeKey(data.robloxKey);
    if (data.robloxState) window.Projecto9xRoblox.applySnapshot(data.robloxState);
    if (data.robloxIngest) window.Projecto9xRoblox.applyIngestStatus(data.robloxIngest);
    if (data.alertsStatus) window.Projecto9xRoblox.applyAlertsStatus(data.alertsStatus);
    if (data.streams) window.Projecto9xRoblox.applyStreams(Array.from(state.streams.values()));
  }
  if (window.Projecto9xKidsShorts) {
    window.Projecto9xKidsShorts.init({ apiJson, notify, refreshAccounts: refreshAccountsFromServer });
    if (data.kidsShorts) window.Projecto9xKidsShorts.applySnapshot(data.kidsShorts);
  }
  if (window.Projecto9xFacebook) {
    window.Projecto9xFacebook.init({
      apiJson,
      notify,
      getAccounts: () => state.accounts,
      getGrowthClips: () => window.Projecto9xGrowth?.getClips?.() || [],
      openAddFacebookAccount: () => {
        if (dom.accPlatform) {
          dom.accPlatform.value = 'facebook';
          syncAccountFormFields();
        }
        window.Projecto9xHub?.openPlatform('facebook', 'accounts');
        document.getElementById('fbShortTokenInput')?.focus();
      },
      onAccountsUpdated: (accs) => {
        if (Array.isArray(accs)) {
          state.accounts = accs;
          renderAccounts();
          renderAccountSelect();
        }
      }
    });
    if (data.facebook) window.Projecto9xFacebook.applySnapshot(data.facebook);
  }
  if (window.Projecto9xSafety) {
    window.Projecto9xSafety.init({
      apiJson,
      notify,
      openAccountsTab: () => {
        if (window.Projecto9xHub?.openPlatform) {
          window.Projecto9xHub.openPlatform('tiktok', 'accounts');
        } else {
          switchTab('accounts');
        }
      }
    });
    if (data.safety) window.Projecto9xSafety.applySnapshot(data.safety);
  }
  if (window.Projecto9xWarmup) {
    window.Projecto9xWarmup.init({
      apiJson,
      notify,
      onStateUpdated: (wu) => {
        window.Projecto9xHub?.updateData?.({ warmup: wu });
      }
    });
    window.Projecto9xWarmup.refresh(true);
  }
  if (window.Projecto9xHub) {
    window.Projecto9xHub.init({
      switchTabRaw: switchTab,
      getState: () => ({
        accounts: state.accounts,
        streams: Array.from(state.streams.values()),
        monitors: state.monitors
      }),
      onPlatformChanged: (platformId) => {
        applyAccountFormPlatformScope(platformId);
        renderAccounts();
        renderAccountSelect();
        renderStreams();
        renderMonitors(true);
        window.Projecto9xRoblox?.refreshAccountsDropdown(['tiktok', 'youtube', 'facebook'].includes(platformId) ? platformId : '');
        window.Projecto9xGrowth?.setActivePlatform?.(platformId);
        window.Projecto9xPro?.setActivePlatform?.(platformId);
        if (platformId === 'voice') {
          window.VoiceStudioUI?.ensureLoaded?.();
        }
      }
    });
    window.Projecto9xHub.updateData({
      growth: data.growth,
      analytics: data.analytics,
      kidsShorts: data.kidsShorts,
      facebook: data.facebook,
      vpn: data.vpn
    });
  }
  state.bootstrapped = true;
  window.Projecto9xVtuber?.reload();
}

async function connectPanel() {
  const status = document.getElementById('startupStatus');
  const message = document.getElementById('startupMessage');
  const retry = document.getElementById('startupRetry');
  status.hidden = false;
  message.textContent = 'Conectando con el servidor…';
  retry.hidden = true;
  try {
    const auth = await fetchAuthStatus();
    if (auth.pinEnabled && !auth.authenticated) {
      status.hidden = true;
      openPinLockModal('');
      return;
    }
    await loadBootstrap();
    connectSSE();
    status.hidden = true;
  } catch (err) {
    message.textContent = 'No se pudo conectar con el servidor. Comprueba la conexión e inténtalo de nuevo.';
    retry.hidden = false;
    notify(err.message || 'No se pudo cargar el panel.', true);
  }
}

function init() {
  initTabs();
  bindEvents();
  document.getElementById('startupRetry').addEventListener('click', connectPanel);
  connectPanel();
}

init();
