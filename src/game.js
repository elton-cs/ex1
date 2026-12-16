import * as THREE from 'https://cdn.jsdelivr.net/npm/three@0.170.0/build/three.module.js';

const viewportEl = document.getElementById('viewport');
const VIRTUAL_WIDTH = Number(viewportEl?.dataset.vw || 1280);
const VIRTUAL_HEIGHT = Number(viewportEl?.dataset.vh || 720);

const canvas = document.getElementById('game-canvas');
const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: false, powerPreference: 'high-performance' });
renderer.setSize(VIRTUAL_WIDTH, VIRTUAL_HEIGHT, false);
renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
renderer.toneMapping = THREE.ACESFilmicToneMapping;
renderer.toneMappingExposure = 1.18;
renderer.outputColorSpace = THREE.SRGBColorSpace;

const scene = new THREE.Scene();
scene.background = new THREE.Color(0x020617);
scene.fog = new THREE.FogExp2(0x020617, 0.00042);

const BASE_CAM_POS = new THREE.Vector3(0, -68, 890);
const camera = new THREE.PerspectiveCamera(45, VIRTUAL_WIDTH / VIRTUAL_HEIGHT, 1, 3200);
camera.position.copy(BASE_CAM_POS);
camera.lookAt(0, 0, 0);

// --- Lighting ---
scene.add(new THREE.HemisphereLight(0x7dd3fc, 0x0f172a, 0.85));

const keyLight = new THREE.DirectionalLight(0xffffff, 1.55);
keyLight.position.set(160, 280, 440);
scene.add(keyLight);

const rimLight = new THREE.DirectionalLight(0x38bdf8, 0.9);
rimLight.position.set(-240, -180, -140);
scene.add(rimLight);

const accentLight = new THREE.DirectionalLight(0xa855f7, 0.45);
accentLight.position.set(260, -120, -180);
scene.add(accentLight);

// --- Procedural Web Audio Sound Engine ---
class SoundEngine {
  constructor() {
    this.ctx = null;
    this.noiseBuffer = null;
    this.muted = localStorage.getItem('invaders_muted') === '1';
    this.updateButton();
  }

  ensureContext() {
    if (this.muted) return null;
    if (!this.ctx) {
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (!AudioCtx) return null;
      this.ctx = new AudioCtx();
      this.noiseBuffer = this.createNoiseBuffer(this.ctx);
    }
    if (this.ctx.state === 'suspended') {
      this.ctx.resume().catch(() => {});
    }
    return this.ctx;
  }

  createNoiseBuffer(ctx) {
    const length = ctx.sampleRate * 0.6;
    const buffer = ctx.createBuffer(1, length, ctx.sampleRate);
    const data = buffer.getChannelData(0);
    for (let i = 0; i < length; i++) {
      data[i] = Math.random() * 2 - 1;
    }
    return buffer;
  }

  toggleMute() {
    this.muted = !this.muted;
    localStorage.setItem('invaders_muted', this.muted ? '1' : '0');
    this.updateButton();
    if (!this.muted) {
      this.ensureContext();
      this.playUiBlip();
    }
  }

  updateButton() {
    const btn = document.getElementById('mute-btn');
    if (!btn) return;
    btn.textContent = this.muted ? 'SFX OFF' : 'SFX ON';
    btn.classList.toggle('muted', this.muted);
  }

  playUiBlip() {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = 'sine';
    osc.frequency.setValueAtTime(660, now);
    osc.frequency.exponentialRampToValueAtTime(990, now + 0.06);
    gain.gain.setValueAtTime(0.08, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.07);
    osc.connect(gain).connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.08);
  }

  playLaser(slot = 0) {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime;
    const baseFreq = 780 + slot * 75;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = 'sawtooth';
    osc.frequency.setValueAtTime(baseFreq, now);
    osc.frequency.exponentialRampToValueAtTime(170, now + 0.11);

    const filter = ctx.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.setValueAtTime(2800, now);
    filter.frequency.exponentialRampToValueAtTime(600, now + 0.11);

    gain.gain.setValueAtTime(0.085, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.12);

    osc.connect(filter).connect(gain).connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.13);
  }

  playEnemyShot() {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = 'triangle';
    osc.frequency.setValueAtTime(340, now);
    osc.frequency.exponentialRampToValueAtTime(110, now + 0.12);
    gain.gain.setValueAtTime(0.055, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.13);
    osc.connect(gain).connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.14);
  }

  playExplosion(row = 1) {
    const ctx = this.ensureContext();
    if (!ctx || !this.noiseBuffer) return;
    const now = ctx.currentTime;

    // Noise burst
    const src = ctx.createBufferSource();
    src.buffer = this.noiseBuffer;
    const filter = ctx.createBiquadFilter();
    filter.type = 'bandpass';
    filter.frequency.setValueAtTime(900 - row * 120, now);
    filter.frequency.exponentialRampToValueAtTime(160, now + 0.24);
    filter.Q.value = 1.2;

    const gain = ctx.createGain();
    gain.gain.setValueAtTime(0.16, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.25);

    src.connect(filter).connect(gain).connect(ctx.destination);
    src.start(now);
    src.stop(now + 0.26);

    // Sub thump
    const osc = ctx.createOscillator();
    const subGain = ctx.createGain();
    osc.type = 'sine';
    osc.frequency.setValueAtTime(160 - row * 15, now);
    osc.frequency.exponentialRampToValueAtTime(38, now + 0.18);
    subGain.gain.setValueAtTime(0.16, now);
    subGain.gain.exponentialRampToValueAtTime(0.001, now + 0.19);
    osc.connect(subGain).connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.2);
  }

  playPlayerHit() {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = 'square';
    osc.frequency.setValueAtTime(220, now);
    osc.frequency.linearRampToValueAtTime(95, now + 0.22);
    gain.gain.setValueAtTime(0.13, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.24);
    osc.connect(gain).connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.25);
  }

  playWaveClear() {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const notes = [523.25, 659.25, 783.99, 1046.5];
    const now = ctx.currentTime;
    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      const start = now + idx * 0.075;
      osc.type = 'triangle';
      osc.frequency.setValueAtTime(freq, start);
      gain.gain.setValueAtTime(0.09, start);
      gain.gain.exponentialRampToValueAtTime(0.001, start + 0.26);
      osc.connect(gain).connect(ctx.destination);
      osc.start(start);
      osc.stop(start + 0.28);
    });
  }

  playGameOver() {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const notes = [392.0, 349.23, 311.13, 261.63];
    const now = ctx.currentTime;
    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      const start = now + idx * 0.14;
      osc.type = 'sawtooth';
      osc.frequency.setValueAtTime(freq, start);
      const filter = ctx.createBiquadFilter();
      filter.type = 'lowpass';
      filter.frequency.setValueAtTime(1100, start);
      gain.gain.setValueAtTime(0.08, start);
      gain.gain.exponentialRampToValueAtTime(0.001, start + 0.32);
      osc.connect(filter).connect(gain).connect(ctx.destination);
      osc.start(start);
      osc.stop(start + 0.34);
    });
  }
}

const sfx = new SoundEngine();
window.__toggleMute = () => sfx.toggleMute();
document.getElementById('mute-btn')?.addEventListener('click', () => sfx.toggleMute());
window.addEventListener('keydown', () => sfx.ensureContext(), { once: true });
window.addEventListener('pointerdown', () => sfx.ensureContext(), { once: true });

// --- 3D Environment: Multi-layer Starfield, Nebula & Arena Grid ---
function createStarLayer(count, size, speed, zMin, zMax, palette) {
  const pos = new Float32Array(count * 3);
  const colors = new Float32Array(count * 3);
  const tmp = new THREE.Color();
  for (let i = 0; i < count; i++) {
    pos[i * 3] = (Math.random() - 0.5) * 1900;
    pos[i * 3 + 1] = (Math.random() - 0.5) * 1100;
    pos[i * 3 + 2] = zMin - Math.random() * (zMax - zMin);
    tmp.setHex(palette[i % palette.length]);
    colors[i * 3] = tmp.r;
    colors[i * 3 + 1] = tmp.g;
    colors[i * 3 + 2] = tmp.b;
  }
  const geo = new THREE.BufferGeometry();
  geo.setAttribute('position', new THREE.BufferAttribute(pos, 3));
  geo.setAttribute('color', new THREE.BufferAttribute(colors, 3));
  const mat = new THREE.PointsMaterial({
    size,
    vertexColors: true,
    transparent: true,
    opacity: 0.88,
  });
  const points = new THREE.Points(geo, mat);
  scene.add(points);
  return { points, geo, count, speed };
}

const starLayers = [
  createStarLayer(220, 1.8, 22, 260, 750, [0x64748b, 0x94a3b8, 0x475569]),
  createStarLayer(140, 3.0, 58, 120, 360, [0xe2e8f0, 0x7dd3fc, 0xc4b5fd, 0xfde68a]),
];

// Subtle 3D perspective arena grid & neon side rails
const arenaGroup = new THREE.Group();
const gridHelper = new THREE.GridHelper(1600, 26, 0x1e3a5f, 0x0f172a);
gridHelper.rotation.x = Math.PI * 0.5;
gridHelper.position.set(0, 0, -90);
if (Array.isArray(gridHelper.material)) {
  gridHelper.material.forEach((m) => {
    m.transparent = true;
    m.opacity = 0.28;
  });
} else {
  gridHelper.material.transparent = true;
  gridHelper.material.opacity = 0.28;
}
arenaGroup.add(gridHelper);

const railGeo = new THREE.BoxGeometry(4, 690, 6);
const railMat = new THREE.MeshStandardMaterial({
  color: 0x1e293b,
  emissive: 0x0ea5e9,
  emissiveIntensity: 0.45,
  roughness: 0.3,
  metalness: 0.8,
});
const leftRail = new THREE.Mesh(railGeo, railMat);
leftRail.position.set(-634, 0, -6);
const rightRail = new THREE.Mesh(railGeo, railMat);
rightRail.position.set(634, 0, -6);
arenaGroup.add(leftRail, rightRail);
scene.add(arenaGroup);

// --- Shared Geometries & Materials ---
const playerColors = [0x38bdf8, 0x34d399, 0xfbbf24, 0xfb7185];
const rowColors = [0xf43f5e, 0xa855f7, 0xf97316];

const shipBodyGeo = new THREE.ConeGeometry(10, 42, 6);
const shipWingGeo = new THREE.BoxGeometry(42, 12, 3.5);
const shipWingTipGeo = new THREE.BoxGeometry(5, 18, 5);
const shipCanopyGeo = new THREE.SphereGeometry(5.8, 12, 10);
const thrusterGeo = new THREE.ConeGeometry(4.2, 16, 8);
const shieldGeo = new THREE.IcosahedronGeometry(29, 1);
const muzzleGeo = new THREE.SphereGeometry(4.5, 8, 8);

const saucerDiscGeo = new THREE.CylinderGeometry(19, 22, 8, 12);
const saucerDomeGeo = new THREE.SphereGeometry(10, 12, 10);
const saucerRingGeo = new THREE.TorusGeometry(23, 2.2, 8, 24);

const heavyHullGeo = new THREE.OctahedronGeometry(16, 0);
const heavyClawGeo = new THREE.BoxGeometry(7, 20, 7);
const heavyCoreGeo = new THREE.SphereGeometry(7, 10, 10);

const scoutBodyGeo = new THREE.OctahedronGeometry(14, 0);
const scoutWingGeo = new THREE.BoxGeometry(36, 7, 3);
const scoutEyeGeo = new THREE.BoxGeometry(10, 4, 8);

const bulletCoreGeo = new THREE.CapsuleGeometry(3.2, 12, 4, 8);
const bulletHaloGeo = new THREE.CapsuleGeometry(5.5, 15, 4, 8);

const sparkGeo = new THREE.BoxGeometry(4.5, 4.5, 4.5);
const shardGeo = new THREE.TetrahedronGeometry(6.5, 0);
const ringGeo = new THREE.RingGeometry(10, 14, 24);

function createPlayerShip(slot) {
  const color = playerColors[slot] || 0x38bdf8;
  const group = new THREE.Group();

  const hullMat = new THREE.MeshStandardMaterial({
    color,
    emissive: color,
    emissiveIntensity: 0.25,
    roughness: 0.28,
    metalness: 0.72,
    transparent: true,
  });
  const trimMat = new THREE.MeshStandardMaterial({
    color: 0x1e293b,
    roughness: 0.35,
    metalness: 0.85,
    transparent: true,
  });
  const canopyMat = new THREE.MeshStandardMaterial({
    color: 0xe0f2fe,
    emissive: color,
    emissiveIntensity: 0.7,
    roughness: 0.1,
    metalness: 0.9,
    transparent: true,
  });

  const body = new THREE.Mesh(shipBodyGeo, hullMat);
  body.scale.set(1, 1, 0.55);
  group.add(body);

  const wings = new THREE.Mesh(shipWingGeo, trimMat);
  wings.position.set(0, -6, -1);
  group.add(wings);

  const leftTip = new THREE.Mesh(shipWingTipGeo, hullMat);
  leftTip.position.set(-19, -2, 0);
  const rightTip = new THREE.Mesh(shipWingTipGeo, hullMat);
  rightTip.position.set(19, -2, 0);
  group.add(leftTip, rightTip);

  const canopy = new THREE.Mesh(shipCanopyGeo, canopyMat);
  canopy.position.set(0, 2, 5);
  canopy.scale.set(0.85, 1.45, 0.65);
  group.add(canopy);

  // Dual thrusters
  const flameMat = new THREE.MeshBasicMaterial({
    color: 0x7dd3fc,
    transparent: true,
    opacity: 0.9,
    blending: THREE.AdditiveBlending,
    depthWrite: false,
  });
  const leftFlame = new THREE.Mesh(thrusterGeo, flameMat);
  leftFlame.rotation.x = Math.PI;
  leftFlame.position.set(-7, -23, 0);
  const rightFlame = new THREE.Mesh(thrusterGeo, flameMat);
  rightFlame.rotation.x = Math.PI;
  rightFlame.position.set(7, -23, 0);
  group.add(leftFlame, rightFlame);

  // Energy shield bubble (shown when invulnerable)
  const shieldMat = new THREE.MeshBasicMaterial({
    color,
    wireframe: true,
    transparent: true,
    opacity: 0,
    blending: THREE.AdditiveBlending,
    depthWrite: false,
  });
  const shield = new THREE.Mesh(shieldGeo, shieldMat);
  group.add(shield);

  // Muzzle flash
  const muzzleMat = new THREE.MeshBasicMaterial({
    color: 0xffffff,
    transparent: true,
    opacity: 0,
    blending: THREE.AdditiveBlending,
    depthWrite: false,
  });
  const muzzle = new THREE.Mesh(muzzleGeo, muzzleMat);
  muzzle.position.set(0, 24, 0);
  group.add(muzzle);

  group.userData = {
    color,
    hullMat,
    trimMat,
    canopyMat,
    leftFlame,
    rightFlame,
    shield,
    muzzle,
    muzzleTimer: 0,
    recoil: 0,
  };
  return group;
}

function createInvaderMesh(row) {
  const color = rowColors[row] || 0xf43f5e;
  const group = new THREE.Group();

  const bodyMat = new THREE.MeshStandardMaterial({
    color,
    emissive: color,
    emissiveIntensity: 0.32,
    roughness: 0.32,
    metalness: 0.65,
  });
  const darkMat = new THREE.MeshStandardMaterial({
    color: 0x0f172a,
    roughness: 0.4,
    metalness: 0.85,
  });
  const coreMat = new THREE.MeshBasicMaterial({ color: 0xfef08a });

  if (row === 0) {
    // Command Saucer
    const disc = new THREE.Mesh(saucerDiscGeo, bodyMat);
    disc.rotation.x = Math.PI * 0.5;
    const dome = new THREE.Mesh(saucerDomeGeo, coreMat);
    dome.position.set(0, 2, 4);
    const ring = new THREE.Mesh(saucerRingGeo, darkMat);
    ring.rotation.x = Math.PI * 0.35;
    group.add(disc, dome, ring);
    group.userData = { color, spinner: ring, core: dome };
  } else if (row === 1) {
    // Heavy Dreadnought
    const hull = new THREE.Mesh(heavyHullGeo, bodyMat);
    hull.scale.set(1.15, 0.9, 0.8);
    const leftClaw = new THREE.Mesh(heavyClawGeo, darkMat);
    leftClaw.position.set(-16, -6, 2);
    leftClaw.rotation.z = 0.25;
    const rightClaw = new THREE.Mesh(heavyClawGeo, darkMat);
    rightClaw.position.set(16, -6, 2);
    rightClaw.rotation.z = -0.25;
    const core = new THREE.Mesh(heavyCoreGeo, coreMat);
    core.position.set(0, 0, 10);
    group.add(hull, leftClaw, rightClaw, core);
    group.userData = { color, leftClaw, rightClaw, core };
  } else {
    // Scout Swarmer
    const body = new THREE.Mesh(scoutBodyGeo, bodyMat);
    const wings = new THREE.Mesh(scoutWingGeo, darkMat);
    wings.position.set(0, 3, -2);
    const eye = new THREE.Mesh(scoutEyeGeo, coreMat);
    eye.position.set(0, -2, 10);
    group.add(body, wings, eye);
    group.userData = { color, wings, core: eye };
  }

  return group;
}

function createBulletMesh(isPlayer, owner) {
  const color = isPlayer ? (playerColors[owner] || 0x38bdf8) : 0xef4444;
  const group = new THREE.Group();

  const coreMat = new THREE.MeshBasicMaterial({ color: 0xffffff });
  const haloMat = new THREE.MeshBasicMaterial({
    color,
    transparent: true,
    opacity: 0.65,
    blending: THREE.AdditiveBlending,
    depthWrite: false,
  });

  const core = new THREE.Mesh(bulletCoreGeo, coreMat);
  const halo = new THREE.Mesh(bulletHaloGeo, haloMat);
  group.add(core, halo);
  group.userData = { color };
  return group;
}

function createMesh(el) {
  const kind = el.dataset.kind;
  if (kind === 'player') return createPlayerShip(Number(el.dataset.slot || 0));
  if (kind === 'invader') return createInvaderMesh(Number(el.dataset.row || 0));
  return createBulletMesh(el.dataset.player === '1', Number(el.dataset.owner || 0));
}

function disposeObject(obj) {
  obj.traverse((child) => {
    if (child.material) {
      if (Array.isArray(child.material)) child.material.forEach((m) => m.dispose());
      else child.material.dispose();
    }
  });
}

// --- VFX: Explosions, Shockwaves, Camera Shake, Popups ---
const entities = new Map();
const particles = [];
const flashLights = [];

let shakeIntensity = 0;
function addShake(amount) {
  shakeIntensity = Math.min(shakeIntensity + amount, 24);
}

function spawnFlash(x, y, color, intensity = 6) {
  const light = new THREE.PointLight(color, intensity, 220, 2);
  light.position.set(x, y, 24);
  scene.add(light);
  flashLights.push({ light, life: 0.16, maxLife: 0.16, intensity });
}

function spawnExplosion(x, y, color, count = 14) {
  spawnFlash(x, y, color, 8);
  addShake(4.5);

  // Expanding shockwave ring
  const ringMat = new THREE.MeshBasicMaterial({
    color,
    side: THREE.DoubleSide,
    transparent: true,
    opacity: 0.9,
    blending: THREE.AdditiveBlending,
    depthWrite: false,
  });
  const ring = new THREE.Mesh(ringGeo, ringMat);
  ring.position.set(x, y, 2);
  scene.add(ring);
  particles.push({
    mesh: ring,
    vx: 0,
    vy: 0,
    vz: 0,
    rx: 0,
    ry: 0,
    life: 0.28,
    maxLife: 0.28,
    isRing: true,
  });

  // Sparks & tumbling shards
  for (let i = 0; i < count; i++) {
    const isShard = i % 3 === 0;
    const mat = new THREE.MeshBasicMaterial({
      color: i % 4 === 0 ? 0xffffff : color,
      transparent: true,
      opacity: 1,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
    });
    const mesh = new THREE.Mesh(isShard ? shardGeo : sparkGeo, mat);
    mesh.position.set(x, y, 0);
    scene.add(mesh);
    const angle = Math.random() * Math.PI * 2;
    const speed = 90 + Math.random() * 240;
    particles.push({
      mesh,
      vx: Math.cos(angle) * speed,
      vy: Math.sin(angle) * speed,
      vz: (Math.random() - 0.5) * 160,
      rx: (Math.random() - 0.5) * 14,
      ry: (Math.random() - 0.5) * 14,
      life: 0.42 + Math.random() * 0.18,
      maxLife: 0.55,
      isRing: false,
    });
  }
}

const popupsEl = document.getElementById('popups');
const projVec = new THREE.Vector3();

function spawnScorePopup(x, y, text, colorHex) {
  if (!popupsEl) return;
  projVec.set(x, y, 0).project(camera);
  const px = (projVec.x * 0.5 + 0.5) * VIRTUAL_WIDTH;
  const py = (-projVec.y * 0.5 + 0.5) * VIRTUAL_HEIGHT;

  const el = document.createElement('div');
  el.className = 'score-popup';
  el.textContent = text;
  el.style.left = `${px}px`;
  el.style.top = `${py}px`;
  el.style.color = `#${colorHex.toString(16).padStart(6, '0')}`;
  popupsEl.appendChild(el);
  setTimeout(() => el.remove(), 760);
}

let waveBannerTimer = null;
function showWaveBanner(wave) {
  const banner = document.getElementById('wave-banner');
  if (!banner) return;
  const title = banner.querySelector('.wb-title');
  if (title) title.textContent = `WAVE ${wave}`;
  banner.classList.add('show');
  clearTimeout(waveBannerTimer);
  waveBannerTimer = setTimeout(() => banner.classList.remove('show'), 1800);
}

let damageTimer = null;
function flashDamageVignette() {
  const vig = document.getElementById('damage-vignette');
  if (!vig) return;
  vig.classList.add('active');
  clearTimeout(damageTimer);
  damageTimer = setTimeout(() => vig.classList.remove('active'), 220);
}

// --- Stage Synchronization ---
let lastWave = 0;
let lastGameOver = false;

function syncFromStage() {
  const stage = document.getElementById('stage');
  if (!stage) return;

  const wave = Number(stage.dataset.wave || 1);
  const gameOver = stage.dataset.gameover === '1';

  if (lastWave !== 0 && wave > lastWave) {
    showWaveBanner(wave);
    sfx.playWaveClear();
    addShake(6);
  } else if (lastWave === 0 && wave >= 1) {
    showWaveBanner(wave);
  }
  lastWave = wave;

  if (!lastGameOver && gameOver) {
    sfx.playGameOver();
    addShake(14);
  }
  lastGameOver = gameOver;

  const seen = new Set();
  for (const el of stage.querySelectorAll('.entity')) {
    const id = el.id;
    seen.add(id);
    const tx = Number(el.dataset.x || 0);
    const ty = -Number(el.dataset.y || 0);
    const kind = el.dataset.kind;
    const lives = Number(el.dataset.lives || 1);
    const invuln = Number(el.dataset.invuln || 0);
    const cooldown = Number(el.dataset.cooldown || 0);
    const row = Number(el.dataset.row || 0);

    let entry = entities.get(id);
    if (!entry) {
      const mesh = createMesh(el);
      mesh.position.set(tx, ty, kind === 'invader' ? 90 : 0);
      mesh.scale.setScalar(kind === 'bullet' ? 0.6 : 0.1);
      scene.add(mesh);

      if (kind === 'bullet') {
        if (el.dataset.player !== '1') {
          sfx.playEnemyShot();
        }
      }

      entry = {
        mesh,
        kind,
        row,
        tx,
        ty,
        lives,
        invuln,
        cooldown,
        spawnScale: kind === 'bullet' ? 0.6 : 0.1,
      };
      entities.set(id, entry);
    } else {
      // Detect player shot (cooldown jumped up)
      if (kind === 'player' && cooldown > entry.cooldown) {
        sfx.playLaser(Number(el.dataset.slot || 0));
        entry.mesh.userData.muzzleTimer = 0.08;
        entry.mesh.userData.recoil = 7;
      }
      // Detect player hit (lives dropped)
      if (kind === 'player' && lives < entry.lives) {
        sfx.playPlayerHit();
        addShake(11);
        flashDamageVignette();
        spawnExplosion(entry.mesh.position.x, entry.mesh.position.y, entry.mesh.userData.color, 18);
      }

      entry.tx = tx;
      entry.ty = ty;
      entry.lives = lives;
      entry.invuln = invuln;
      entry.cooldown = cooldown;
    }
  }

  for (const [id, entry] of entities.entries()) {
    if (!seen.has(id)) {
      if (entry.kind === 'invader') {
        const color = entry.mesh.userData.color || 0xf43f5e;
        const pts = (3 - entry.row) * 10 + 10;
        spawnExplosion(entry.mesh.position.x, entry.mesh.position.y, color, 15);
        spawnScorePopup(entry.mesh.position.x, entry.mesh.position.y, `+${pts}`, color);
        sfx.playExplosion(entry.row);
      }
      scene.remove(entry.mesh);
      disposeObject(entry.mesh);
      entities.delete(id);
    }
  }
}

const observer = new MutationObserver(syncFromStage);
const stageEl = document.getElementById('stage');
if (stageEl) {
  observer.observe(stageEl, { childList: true, subtree: true, attributes: true });
  syncFromStage();
}

// --- Main Render & Animation Loop ---
let last = performance.now();
function animate(now) {
  requestAnimationFrame(animate);
  const dt = Math.min((now - last) / 1000, 0.05);
  last = now;

  // Parallax starfield
  for (const layer of starLayers) {
    const pos = layer.geo.attributes.position;
    for (let i = 0; i < layer.count; i++) {
      let y = pos.getY(i) - layer.speed * dt;
      if (y < -550) y = 550;
      pos.setY(i, y);
    }
    pos.needsUpdate = true;
  }

  // Camera shake decay
  if (shakeIntensity > 0.05) {
    camera.position.x = BASE_CAM_POS.x + (Math.random() - 0.5) * shakeIntensity;
    camera.position.y = BASE_CAM_POS.y + (Math.random() - 0.5) * shakeIntensity;
    shakeIntensity *= Math.exp(-14 * dt);
  } else {
    camera.position.x = BASE_CAM_POS.x;
    camera.position.y = BASE_CAM_POS.y;
    shakeIntensity = 0;
  }

  const alpha = 1 - Math.exp(-26 * dt);
  for (const entry of entities.values()) {
    const prevX = entry.mesh.position.x;
    entry.mesh.position.x += (entry.tx - prevX) * alpha;
    entry.mesh.position.y += (entry.ty - entry.mesh.position.y) * alpha;
    entry.mesh.position.z += (0 - entry.mesh.position.z) * Math.min(1, 10 * dt);

    // Smooth spawn-in scale
    if (entry.spawnScale < 1) {
      entry.spawnScale = Math.min(1, entry.spawnScale + dt * 6.5);
      entry.mesh.scale.setScalar(entry.spawnScale);
    }

    if (entry.kind === 'invader') {
      const vx = entry.tx - prevX;
      entry.mesh.rotation.z = THREE.MathUtils.clamp(-vx * 0.018, -0.28, 0.28);
      entry.mesh.rotation.x = Math.sin(now * 0.0045 + entry.tx * 0.01) * 0.22;
      const ud = entry.mesh.userData;
      if (ud.spinner) ud.spinner.rotation.z += 3.2 * dt;
      if (ud.leftClaw && ud.rightClaw) {
        const snap = Math.sin(now * 0.008 + entry.tx * 0.02) * 0.18;
        ud.leftClaw.rotation.z = 0.25 + snap;
        ud.rightClaw.rotation.z = -0.25 - snap;
      }
      if (ud.core) {
        const pulse = 0.9 + Math.sin(now * 0.01) * 0.15;
        ud.core.scale.setScalar(pulse);
      }
    } else if (entry.kind === 'player') {
      const ud = entry.mesh.userData;
      const vx = entry.tx - prevX;
      entry.mesh.rotation.z = THREE.MathUtils.clamp(-vx * 0.028, -0.42, 0.42);
      entry.mesh.rotation.y = THREE.MathUtils.clamp(vx * 0.018, -0.35, 0.35);

      // Recoil offset
      if (ud.recoil > 0.05) {
        entry.mesh.position.y -= ud.recoil;
        ud.recoil *= Math.exp(-22 * dt);
      }

      // Thruster flicker
      const flicker = 0.8 + Math.random() * 0.5;
      ud.leftFlame.scale.set(1, flicker, 1);
      ud.rightFlame.scale.set(1, flicker, 1);

      // Muzzle flash
      if (ud.muzzleTimer > 0) {
        ud.muzzleTimer -= dt;
        ud.muzzle.material.opacity = Math.max(0, ud.muzzleTimer / 0.08);
        ud.muzzle.scale.setScalar(1.4);
      } else {
        ud.muzzle.material.opacity = 0;
      }

      if (entry.lives <= 0) {
        entry.mesh.visible = false;
      } else {
        entry.mesh.visible = true;
        const blink = entry.invuln > 0 && Math.floor(now / 70) % 2 === 0;
        const opacity = blink ? 0.35 : 1.0;
        ud.hullMat.opacity = opacity;
        ud.trimMat.opacity = opacity;
        ud.canopyMat.opacity = opacity;

        if (entry.invuln > 0) {
          ud.shield.rotation.y += 2.5 * dt;
          ud.shield.material.opacity = 0.35 + Math.sin(now * 0.02) * 0.15;
        } else {
          ud.shield.material.opacity = 0;
        }
      }
    }
  }

  // Update explosion particles & shockwaves
  for (let i = particles.length - 1; i >= 0; i--) {
    const p = particles[i];
    p.life -= dt;
    if (p.life <= 0) {
      scene.remove(p.mesh);
      p.mesh.material.dispose();
      particles.splice(i, 1);
    } else {
      const t = 1 - p.life / p.maxLife;
      if (p.isRing) {
        const s = 1 + t * 3.8;
        p.mesh.scale.setScalar(s);
        p.mesh.material.opacity = (1 - t) * 0.85;
      } else {
        p.mesh.position.x += p.vx * dt;
        p.mesh.position.y += p.vy * dt;
        p.mesh.position.z += p.vz * dt;
        p.mesh.rotation.x += p.rx * dt;
        p.mesh.rotation.y += p.ry * dt;
        p.mesh.material.opacity = p.life / p.maxLife;
      }
    }
  }

  // Update dynamic flash lights
  for (let i = flashLights.length - 1; i >= 0; i--) {
    const fl = flashLights[i];
    fl.life -= dt;
    if (fl.life <= 0) {
      scene.remove(fl.light);
      flashLights.splice(i, 1);
    } else {
      fl.light.intensity = (fl.life / fl.maxLife) * fl.intensity;
    }
  }

  renderer.render(scene, camera);
}
requestAnimationFrame(animate);
