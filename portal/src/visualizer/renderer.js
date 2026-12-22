export const SYNC_DELAY_MS = 120;
const ATTACK_MS = 25;
const RELEASE_MS = 220;
const PEAK_HOLD_MS = 400;
const PEAK_FALL_PER_SECOND = 0.7;
// Bytes below this fraction of 0..255 (-60 dBFS with the server's -80 dB floor) draw as
// zero; the rest stretch to fill 0..1.
const LEVEL_FLOOR = 0.25;
const BACKGROUND = '#05050a';

export const styles = [
    { id: 'bars', label: 'Bars' },
    { id: 'mirror', label: 'Mirror' },
    { id: 'radial', label: 'Radial' },
    { id: 'wave', label: 'Wave' },
];

export const themes = [
    { id: 'neon', label: 'Neon', color: (position, level) => [190 + position * 120, 100, 50 + level * 12] },
    { id: 'sunset', label: 'Sunset', color: (position, level) => [40 - position * 100, 95, 52 + level * 10] },
    { id: 'ocean', label: 'Ocean', color: (position, level) => [220 - position * 60, 85, 45 + level * 15] },
    { id: 'fire', label: 'Fire', color: (_position, level) => [level * 55, 100, 35 + level * 30] },
    { id: 'rainbow', label: 'Rainbow', color: (position, level) => [position * 300, 90, 50 + level * 10] },
    { id: 'mono', label: 'Mono', color: (_position, level) => [0, 0, 55 + level * 40] },
];

export const brightnessModes = [
    { id: 'soft', label: 'Soft', lightness: () => 0.75, alpha: 0.75, glow: () => 0 },
    { id: 'normal', label: 'Normal', lightness: () => 1, alpha: 1, glow: () => 0 },
    { id: 'glow', label: 'Glow', lightness: () => 1.1, alpha: 1, glow: () => 18 },
    {
        id: 'pulse',
        label: 'Pulse',
        lightness: (energy) => 0.55 + energy * 0.7,
        alpha: 1,
        glow: (energy) => energy * 28,
    },
];

export const defaultSettings = { style: 'bars', theme: 'neon', brightness: 'normal' };

export function parseFrame(data) {
    const bytes = new Uint8Array(data);
    const level = (byte) => Math.max(0, (byte / 255 - LEVEL_FLOOR) / (1 - LEVEL_FLOOR));
    return {
        sequence: new DataView(data).getUint32(0, true),
        rms: [level(bytes[4]), level(bytes[5])],
        peak: [level(bytes[6]), level(bytes[7])],
        bands: Array.from(bytes.subarray(8), level),
    };
}

const byId = (list, id) => list.find((entry) => entry.id === id);

// One-pole smoothing: closes about 63% of the gap to the goal every ATTACK_MS or RELEASE_MS.
function follow(current, goal, dt) {
    const time = goal > current ? ATTACK_MS : RELEASE_MS;
    return current + (goal - current) * (1 - Math.exp(-dt / time));
}

function drawBars(context, { width, height, levels, peaks, paint, scale }) {
    const step = width / levels.length;
    const barWidth = step * 0.78;
    levels.forEach((level, index) => {
        const x = index * step + (step - barWidth) / 2;
        const position = index / (levels.length - 1);
        const barHeight = level * height * 0.95;
        paint(position, level);
        context.fillRect(x, height - barHeight, barWidth, barHeight);
        context.fillRect(x, height - peaks[index] * height * 0.95 - 4 * scale, barWidth, 2 * scale);
    });
}

function drawMirror(context, { width, height, levels, paint }) {
    const middle = width / 2;
    const step = middle / levels.length;
    const barWidth = step * 0.7;
    levels.forEach((level, index) => {
        const position = index / (levels.length - 1);
        const half = Math.max(level * height * 0.47, 1);
        paint(position, level);
        context.fillRect(middle + index * step + (step - barWidth) / 2, height / 2 - half, barWidth, half * 2);
        context.fillRect(middle - (index + 1) * step + (step - barWidth) / 2, height / 2 - half, barWidth, half * 2);
    });
}

function drawRadial(context, { width, height, levels, energy, paint }) {
    const size = Math.min(width, height);
    const radius = size * 0.2 * (1 + energy * 0.2);
    const reach = size * 0.27;
    const spokes = levels.length * 2;
    context.lineCap = 'round';
    context.lineWidth = ((Math.PI * 2 * radius) / spokes) * 0.55;
    for (let spoke = 0; spoke < spokes; spoke++) {
        const index = spoke < levels.length ? spoke : spokes - 1 - spoke;
        const level = levels[index];
        const angle = (spoke / spokes) * Math.PI * 2 - Math.PI / 2;
        const cos = Math.cos(angle);
        const sin = Math.sin(angle);
        paint(index / (levels.length - 1), level);
        context.beginPath();
        context.moveTo(width / 2 + cos * radius, height / 2 + sin * radius);
        context.lineTo(width / 2 + cos * (radius + reach * level + 2), height / 2 + sin * (radius + reach * level + 2));
        context.stroke();
    }
    paint(0, energy);
    context.lineWidth = 2 + energy * 6;
    context.beginPath();
    context.arc(width / 2, height / 2, radius * 0.85, 0, Math.PI * 2);
    context.stroke();
}

function traceCurve(context, points) {
    context.lineTo(points[0][0], points[0][1]);
    for (let index = 1; index < points.length - 1; index++) {
        const [x, y] = points[index];
        const [nextX, nextY] = points[index + 1];
        context.quadraticCurveTo(x, y, (x + nextX) / 2, (y + nextY) / 2);
    }
    const [lastX, lastY] = points[points.length - 1];
    context.lineTo(lastX, lastY);
}

function drawWave(context, { width, height, levels, paint, gradient, scale }) {
    const middle = height / 2;
    const step = width / (levels.length - 1);
    const top = levels.map((level, index) => [index * step, middle - level * middle * 0.9 - scale]);
    const bottom = levels.map((level, index) => [index * step, middle + level * middle * 0.9 + scale]).reverse();
    paint(0.5, 0.5);
    context.fillStyle = gradient(0.45);
    context.beginPath();
    traceCurve(context, top);
    traceCurve(context, bottom);
    context.closePath();
    context.fill();
    context.strokeStyle = gradient(1);
    context.lineWidth = 2 * scale;
    for (const points of [top, bottom]) {
        context.beginPath();
        traceCurve(context, points);
        context.stroke();
    }
}

const drawers = { bars: drawBars, mirror: drawMirror, radial: drawRadial, wave: drawWave };

export function createVisualizer(canvas, settings = {}) {
    const context = canvas.getContext('2d');
    const config = { ...defaultSettings, delayMs: SYNC_DELAY_MS, ...settings };
    const queue = [];
    let target = null;
    let levels = [];
    let peaks = [];
    let heldUntil = [];
    let energy = 0;
    let last = performance.now();

    const resize = () => {
        const bounds = canvas.getBoundingClientRect();
        canvas.width = Math.round(bounds.width * devicePixelRatio);
        canvas.height = Math.round(bounds.height * devicePixelRatio);
    };
    const observer = new ResizeObserver(resize);
    observer.observe(canvas);

    const update = (now, dt) => {
        while (queue.length > 0 && queue[0].due <= now) {
            target = queue.shift().frame;
        }
        levels = levels.map((level, index) => follow(level, target?.bands[index] ?? 0, dt));
        peaks = peaks.map((peak, index) => {
            const level = levels[index];
            if (level >= peak) {
                heldUntil[index] = now + PEAK_HOLD_MS;
                return level;
            }
            return now < heldUntil[index] ? peak : Math.max(level, peak - (PEAK_FALL_PER_SECOND * dt) / 1000);
        });
        energy = follow(energy, target ? (target.rms[0] + target.rms[1]) / 2 : 0, dt);
    };

    const draw = () => {
        const { width, height } = canvas;
        context.shadowBlur = 0;
        context.fillStyle = BACKGROUND;
        context.fillRect(0, 0, width, height);
        if (levels.length < 2) {
            return;
        }
        const theme = byId(themes, config.theme);
        const brightness = byId(brightnessModes, config.brightness);
        const scale = devicePixelRatio;
        const lightnessScale = brightness.lightness(energy);
        const color = (position, level, alpha = brightness.alpha) => {
            const [hue, saturation, lightness] = theme.color(position, level);
            return `hsl(${hue} ${saturation}% ${Math.min(lightness * lightnessScale, 95)}% / ${alpha})`;
        };
        const paint = (position, level) => {
            const fill = color(position, level);
            context.fillStyle = fill;
            context.strokeStyle = fill;
            context.shadowColor = fill;
            context.shadowBlur = brightness.glow(energy) * scale;
        };
        const gradient = (alpha) => {
            const fill = context.createLinearGradient(0, 0, width, 0);
            for (let stop = 0; stop <= 8; stop++) {
                fill.addColorStop(stop / 8, color(stop / 8, 0.6, alpha * brightness.alpha));
            }
            return fill;
        };
        drawers[config.style](context, { width, height, levels, peaks, energy, paint, gradient, scale });
    };

    let frameId = requestAnimationFrame(function tick(now) {
        update(now, Math.min(now - last, 100));
        last = now;
        draw();
        frameId = requestAnimationFrame(tick);
    });

    return {
        setLayout(hello) {
            levels = new Array(hello.bands).fill(0);
            peaks = new Array(hello.bands).fill(0);
            heldUntil = new Array(hello.bands).fill(0);
        },
        push(frame) {
            queue.push({ due: performance.now() + config.delayMs, frame });
        },
        reset() {
            queue.length = 0;
            target = null;
        },
        configure(next) {
            Object.assign(config, next);
        },
        destroy() {
            cancelAnimationFrame(frameId);
            observer.disconnect();
        },
    };
}
