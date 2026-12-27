import { followLog, groupMarkers } from './waveform-logs.js';

const RETRY_MS = 2000;
const HEADER_BYTES = 16;
// Where the recording head stays on screen while following, as a fraction of the width.
const HEAD_POSITION = 0.9;
const ZOOM_STEP = 1.5;
// Zoom per pixel of wheel movement, as an exponent. A trackpad pinch arrives as a wheel event
// with ctrlKey set and much smaller deltas than a scroll. The cap keeps a Ctrl+mouse wheel notch
// to about the zoom of a notch without Ctrl.
const WHEEL_ZOOM_RATE = 0.001;
const PINCH_ZOOM_RATE = 0.01;
const MAX_PINCH_DELTA = 10;
const DEFAULT_MS_PER_PIXEL = 20;
// The widest one column draws when zoomed in, in CSS pixels.
const MAX_COLUMN_WIDTH = 10;
// The time per overview pixel grows in steps of this factor, so its peaks hold still between steps.
const OVERVIEW_SCALE_STEP = 1.25;
const MIN_VIEW_BOX_WIDTH = 4;
const RULER_HEIGHT = 24;
const TICK_SPACING = 90;
const TICK_SECONDS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900];
// Badge sizes in CSS pixels. Markers closer together than BADGE_SPACING share a badge.
const BADGE_ROW_HEIGHT = 22;
const BADGE_SPACING = 26;
const BADGE_PADDING = 5;
const MAX_BADGE_WIDTH = 180;
const MIN_LABEL_WIDTH = 50;
// How far the pointer can move between press and release and still count as a click.
const CLICK_TOLERANCE = 4;
const POPOVER_GAP = 6;
const markerColors = { dj: '#f59e0b', members: '#34d399' };
const colors = {
    background: '#05050a',
    ruler: '#14141f',
    text: '#9a9ab0',
    grid: '#2a2a3a',
    wave: '#667eea',
    head: '#ef4444',
    view: 'rgba(255, 255, 255, 0.12)',
};

// The client's copy of the bot's history. Columns sit in a ring by index, and each run is
// a stretch of columns that is continuous in time.
function createHistory({ column_ms: columnMs, capacity }) {
    const peaks = new Int8Array(capacity * 4);
    const runs = [];
    let end = 0;
    const firstIndex = () => Math.max(runs[0]?.index ?? end, end - capacity);
    const timeOf = (run, index) => run.time + (index - run.index) * columnMs;

    return {
        columnMs,
        capacity,
        push(data) {
            const view = new DataView(data);
            const index = Number(view.getBigUint64(0, true));
            const time = Number(view.getBigUint64(8, true));
            const columns = new Int8Array(data, HEADER_BYTES);
            const last = runs.at(-1);
            if (!last || index !== end || time !== timeOf(last, index)) {
                runs.push({ index, time });
            }
            for (let offset = 0; offset < columns.length; offset += 4) {
                peaks.set(columns.subarray(offset, offset + 4), ((index + offset / 4) % capacity) * 4);
            }
            end = index + columns.length / 4;
            while (runs.length > 1 && runs[1].index <= firstIndex()) {
                runs.shift();
            }
        },
        bounds() {
            if (runs.length === 0) {
                return null;
            }
            return { oldest: timeOf(runs[0], firstIndex()), newest: timeOf(runs.at(-1), end) };
        },
        // Calls draw(x, [left min, left max, right min, right max]) for each pixel with audio.
        // Pixel x covers the time slice number `first + x`, and slices are fixed in clock time,
        // so a pixel's peaks stay the same while the view scrolls.
        eachPixel(first, msPerPixel, width, draw) {
            runs.forEach((run, position) => {
                const from = Math.max(run.index, firstIndex());
                const to = runs[position + 1]?.index ?? end;
                const pixelAt = (index) => timeOf(run, index) / msPerPixel - first;
                const indexAt = (x) => run.index + ((first + x) * msPerPixel - run.time) / columnMs;
                const lastPixel = Math.min(width, Math.ceil(pixelAt(to)));
                for (let x = Math.max(0, Math.floor(pixelAt(from))); x < lastPixel; x++) {
                    const low = Math.max(from, Math.floor(indexAt(x)));
                    const high = Math.min(to, Math.ceil(indexAt(x + 1)));
                    if (low >= high) {
                        continue;
                    }
                    const range = [127, -127, 127, -127];
                    for (let index = low; index < high; index++) {
                        const at = (index % capacity) * 4;
                        range[0] = Math.min(range[0], peaks[at]);
                        range[1] = Math.max(range[1], peaks[at + 1]);
                        range[2] = Math.min(range[2], peaks[at + 2]);
                        range[3] = Math.max(range[3], peaks[at + 3]);
                    }
                    draw(x, range);
                }
            });
        },
        // Calls draw(time, columns) for each run with audio between two times. `time` is the start
        // of the first column. Two columns past each end are included, because the curve through a
        // column depends on its neighbors.
        eachRun(left, right, draw) {
            runs.forEach((run, position) => {
                const indexAt = (time) => run.index + (time - run.time) / columnMs;
                const from = Math.max(run.index, firstIndex(), Math.floor(indexAt(left)) - 2);
                const to = Math.min(runs[position + 1]?.index ?? end, Math.ceil(indexAt(right)) + 2);
                if (from >= to) {
                    return;
                }
                const columns = Array.from({ length: to - from }, (_, offset) => {
                    const at = ((from + offset) % capacity) * 4;
                    return peaks.subarray(at, at + 4);
                });
                draw(timeOf(run, from), columns);
            });
        },
    };
}

// Adds a smooth curve through evenly spaced points to the path. Each segment stays between its two
// points, so the curve never shows a peak louder than the recorded one.
function traceCurve(context, points) {
    const slopes = points.map(([x, y], index) => {
        if (index === 0 || index === points.length - 1) {
            return 0;
        }
        const [previousX, previousY] = points[index - 1];
        const [nextX, nextY] = points[index + 1];
        const before = (y - previousY) / (x - previousX);
        const after = (nextY - y) / (nextX - x);
        return before * after > 0 ? (2 * before * after) / (before + after) : 0;
    });
    context.lineTo(...points[0]);
    for (let index = 1; index < points.length; index++) {
        const [fromX, fromY] = points[index - 1];
        const [x, y] = points[index];
        const third = (x - fromX) / 3;
        context.bezierCurveTo(
            fromX + third,
            fromY + slopes[index - 1] * third,
            x - third,
            y - slopes[index] * third,
            x,
            y,
        );
    }
}

function fitText(context, text, maxWidth) {
    if (context.measureText(text).width <= maxWidth) {
        return text;
    }
    const characters = Array.from(text);
    while (characters.length > 0 && context.measureText(`${characters.join('')}…`).width > maxWidth) {
        characters.pop();
    }
    return `${characters.join('')}…`;
}

function listen(element, listeners) {
    for (const [type, listener] of Object.entries(listeners)) {
        element.addEventListener(type, listener, { passive: false });
    }
    return () => {
        for (const [type, listener] of Object.entries(listeners)) {
            element.removeEventListener(type, listener);
        }
    };
}

function createTimeline(canvas, overview, onFollowing, onZoom, onPopover) {
    const context = canvas.getContext('2d');
    const overviewContext = overview.getContext('2d');
    let history = null;
    let msPerPixel = DEFAULT_MS_PER_PIXEL;
    let start = 0;
    let following = true;
    let dirty = true;
    let overviewLeft = 0;
    let overviewMsPerPixel = 0;
    const markers = {};
    // Where each canvas last drew its badges, in device pixels.
    const badges = new Map();

    const width = () => canvas.clientWidth;

    const setFollowing = (next) => {
        following = next;
        dirty = true;
        onFollowing(next);
    };

    const liveStart = ({ oldest, newest }) => Math.max(oldest, newest - width() * msPerPixel * HEAD_POSITION);

    const clampStart = (value) => {
        const bounds = history?.bounds();
        return bounds ? Math.min(Math.max(value, bounds.oldest), liveStart(bounds)) : value;
    };

    const clampZoom = (value) =>
        Math.min(Math.max(value, history.columnMs / MAX_COLUMN_WIDTH), (history.capacity * history.columnMs) / width());

    // Zooming in and back out can miss the original zoom by a rounding error.
    const zoomChanges = (value) => Math.abs(clampZoom(value) - msPerPixel) > 1e-6;

    const zoomTo = (value, x = width() / 2) => {
        if (!history) {
            return;
        }
        const next = clampZoom(value);
        const anchored = start + x * (msPerPixel - next);
        msPerPixel = next;
        start = clampStart(anchored);
        dirty = true;
        onZoom({
            zoomIn: zoomChanges(msPerPixel / ZOOM_STEP),
            zoomOut: zoomChanges(msPerPixel * ZOOM_STEP),
            reset: zoomChanges(DEFAULT_MS_PER_PIXEL),
        });
    };

    const zoom = (factor, x) => zoomTo(msPerPixel * factor, x);

    const moveTo = (value) => {
        const next = clampStart(value);
        if (next !== start) {
            start = next;
            setFollowing(false);
        }
    };

    const pan = (pixels) => moveTo(start + pixels * msPerPixel);

    const drawRuler = (scale, left) => {
        context.fillStyle = colors.ruler;
        context.fillRect(0, 0, canvas.width, RULER_HEIGHT * scale);
        const interval = 1000 * TICK_SECONDS.find((s) => (s * 1000) / msPerPixel >= TICK_SPACING);
        const format = { hour: 'numeric', minute: '2-digit', ...(interval < 60000 && { second: '2-digit' }) };
        context.font = `${11 * scale}px system-ui, sans-serif`;
        context.textBaseline = 'middle';
        const last = left + width() * msPerPixel;
        for (let time = Math.ceil(left / interval) * interval; time < last; time += interval) {
            const x = Math.round(((time - left) / msPerPixel) * scale);
            context.fillStyle = colors.grid;
            context.fillRect(x, 0, scale, canvas.height);
            context.fillStyle = colors.text;
            context.fillText(new Date(time).toLocaleTimeString([], format), x + 4 * scale, (RULER_HEIGHT / 2) * scale);
        }
    };

    const badgeRows = () => Object.keys(markerColors).filter((logType) => markers[logType]);
    const badgesHeight = () => badgeRows().length * BADGE_ROW_HEIGHT;

    // Draws a line for each marker, and a row of badges per log along the bottom of the canvas.
    const drawMarkers = (target, scale, left, msPerDevicePixel, { lineTop, labeled }) => {
        const { width: canvasWidth, height: canvasHeight } = target.canvas;
        const rowHeight = BADGE_ROW_HEIGHT * scale;
        const padding = BADGE_PADDING * scale;
        const xOf = ({ time }) => Math.round((time - left) / msPerDevicePixel);
        const drawn = [];
        target.font = `${12 * scale}px system-ui, sans-serif`;
        target.textBaseline = 'middle';
        const rows = badgeRows().map((logType, row) => ({
            logType,
            top: canvasHeight - badgesHeight() * scale + row * rowHeight,
        }));
        for (const { logType, top } of rows) {
            target.fillStyle = markerColors[logType];
            for (const marker of markers[logType]) {
                target.fillRect(xOf(marker), lineTop, scale, top - lineTop);
            }
        }
        for (const { logType, top } of rows) {
            const groups = groupMarkers(markers[logType], BADGE_SPACING * scale * msPerDevicePixel);
            groups.forEach((group, index) => {
                const x = xOf(group[0]);
                const next = groups[index + 1] ? xOf(groups[index + 1][0]) : Number.POSITIVE_INFINITY;
                if (next < 0 || x > canvasWidth) {
                    return;
                }
                const room = Math.min(next - x - 2 * scale, MAX_BADGE_WIDTH * scale);
                const [{ icon, label }] = group;
                let text = group.length > 1 ? String(group.length) : icon;
                if (labeled && group.length === 1 && room >= MIN_LABEL_WIDTH * scale) {
                    text = fitText(target, `${icon} ${label}`, room - 2 * padding);
                }
                const badgeWidth = target.measureText(text).width + 2 * padding;
                // A shared badge stays on screen while any of its lines does, until the next badge
                // pushes it off.
                const pinned = xOf(group.at(-1)) >= 0 ? Math.max(x, 0) : x;
                const badge = {
                    x: Math.max(x, Math.min(pinned, next - badgeWidth - 2 * scale)),
                    y: top + scale,
                    width: badgeWidth,
                    height: rowHeight - 2 * scale,
                    group,
                };
                target.fillStyle = markerColors[logType];
                target.beginPath();
                target.roundRect(badge.x, badge.y, badge.width, badge.height, 4 * scale);
                target.fill();
                target.fillStyle = colors.background;
                target.fillText(text, badge.x + padding, top + rowHeight / 2);
                drawn.push(badge);
            });
        }
        badges.set(target.canvas, drawn);
    };

    const badgeAt = (event) => {
        const x = event.offsetX * devicePixelRatio;
        const y = event.offsetY * devicePixelRatio;
        return badges
            .get(event.target)
            ?.find((area) => x >= area.x && x < area.x + area.width && y >= area.y && y < area.y + area.height);
    };

    // Opens on hover until the pointer leaves the badge, or on click until dismissed. It stays where
    // it opened, because badges scroll away while following.
    let popover = null;
    const setPopover = (next) => {
        if (next !== popover) {
            popover = next;
            onPopover(next);
        }
    };
    const closeHovered = () => {
        if (!popover?.pinned) {
            setPopover(null);
        }
    };
    const openPopover = (target, badge, pinned) => {
        const top = target.offsetTop + badge.y / devicePixelRatio;
        const above = target === canvas;
        setPopover({
            events: badge.group,
            pinned,
            left: Math.max(badge.x / devicePixelRatio, 0),
            top: above ? null : top + badge.height / devicePixelRatio + POPOVER_GAP,
            bottom: above ? target.offsetParent.clientHeight - top + POPOVER_GAP : null,
        });
    };

    let pressed = null;
    const popoverListeners = {
        pointerdown(event) {
            pressed = { x: event.clientX, y: event.clientY, badge: badgeAt(event), moved: false };
            closeHovered();
        },
        pointermove(event) {
            if (event.buttons !== 0 && pressed) {
                pressed.moved ||= Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) > CLICK_TOLERANCE;
            }
            if (event.pointerType !== 'mouse' || event.buttons !== 0) {
                return;
            }
            const badge = badgeAt(event);
            event.target.style.cursor = badge ? 'pointer' : '';
            if (popover?.pinned) {
                return;
            }
            if (!badge) {
                setPopover(null);
            } else if (popover?.events[0] !== badge.group[0] || popover.events.length !== badge.group.length) {
                openPopover(event.target, badge, false);
            }
        },
        pointerleave: closeHovered,
        wheel: closeHovered,
        click(event) {
            if (pressed.moved) {
                return;
            }
            if (pressed.badge) {
                openPopover(event.target, pressed.badge, true);
            } else {
                setPopover(null);
            }
        },
    };
    // A press on a badge moves the view only once it can no longer be a click.
    const maybeBadgeClick = () => Boolean(pressed.badge) && !pressed.moved;
    const documentListeners = {
        pointerdown({ target }) {
            if (target !== canvas && target !== overview && !target.closest('.waveform-popover')) {
                setPopover(null);
            }
        },
        keydown({ key }) {
            if (key === 'Escape') {
                setPopover(null);
            }
        },
    };

    // The whole history, with both channels in one lane and a box over the slice in view.
    const drawOverview = (scale, { oldest, newest }) => {
        // Leaves room for the newest event's badge.
        const reserved = badgesHeight() > 0 ? BADGE_SPACING * scale : 1;
        const needed = (newest - oldest) / (overview.width - reserved) / history.columnMs;
        const steps = Math.ceil(Math.log(Math.max(needed, 1)) / Math.log(OVERVIEW_SCALE_STEP));
        const msPerDevicePixel = history.columnMs * OVERVIEW_SCALE_STEP ** steps;
        const firstSlice = Math.floor(oldest / msPerDevicePixel);
        overviewLeft = firstSlice * msPerDevicePixel;
        overviewMsPerPixel = msPerDevicePixel * scale;
        const middle = (overview.height - badgesHeight() * scale) / 2;
        const half = middle * 0.95;
        overviewContext.fillStyle = colors.wave;
        history.eachPixel(firstSlice, msPerDevicePixel, overview.width, (x, range) => {
            const high = middle - (Math.max(range[1], range[3]) / 127) * half;
            const low = middle - (Math.min(range[0], range[2]) / 127) * half;
            overviewContext.fillRect(x, high, 1, Math.max(low - high, 1));
        });

        drawMarkers(overviewContext, scale, overviewLeft, msPerDevicePixel, { lineTop: 0, labeled: false });

        const minWidth = MIN_VIEW_BOX_WIDTH * scale;
        const viewLeft = (start - overviewLeft) / msPerDevicePixel;
        const viewWidth = Math.max((width() * msPerPixel) / msPerDevicePixel, minWidth);
        const right = Math.min(viewLeft + viewWidth, overview.width);
        const left = Math.min(viewLeft, right - minWidth);
        overviewContext.fillStyle = colors.view;
        overviewContext.fillRect(left, 0, right - left, overview.height);
        overviewContext.strokeStyle = colors.text;
        overviewContext.lineWidth = scale;
        overviewContext.strokeRect(left + scale / 2, scale / 2, right - left - scale, overview.height - scale);
    };

    const draw = () => {
        const scale = devicePixelRatio;
        context.fillStyle = colors.background;
        context.fillRect(0, 0, canvas.width, canvas.height);
        overviewContext.clearRect(0, 0, overview.width, overview.height);
        const bounds = history?.bounds();
        if (!bounds) {
            return;
        }
        start = following ? liveStart(bounds) : clampStart(start);
        const msPerDevicePixel = msPerPixel / scale;
        const firstSlice = Math.floor(start / msPerDevicePixel);
        // The ruler, waveform and head all start on a whole slice, so they scroll together.
        const left = firstSlice * msPerDevicePixel;
        drawRuler(scale, left);

        const top = RULER_HEIGHT * scale;
        const lane = (canvas.height - badgesHeight() * scale - top) / 2;
        const middles = [top + lane / 2, top + lane * 1.5];
        context.fillStyle = colors.grid;
        context.fillRect(0, top + lane, canvas.width, scale);
        if (badgesHeight() > 0) {
            context.fillRect(0, top + lane * 2, canvas.width, scale);
        }
        for (const middle of middles) {
            context.fillRect(0, middle, canvas.width, scale);
        }

        context.fillStyle = colors.wave;
        const half = (lane / 2) * 0.95;
        const edges = (range, middle, channel) => {
            const high = middle - (range[channel * 2 + 1] / 127) * half;
            const low = middle - (range[channel * 2] / 127) * half;
            return [high, Math.max(low, high + 1)];
        };
        if (msPerDevicePixel < history.columnMs) {
            const columnWidth = history.columnMs / msPerDevicePixel;
            history.eachRun(left, left + canvas.width * msPerDevicePixel, (time, columns) => {
                const runLeft = (time - left) / msPerDevicePixel;
                const runRight = runLeft + columns.length * columnWidth;
                middles.forEach((middle, channel) => {
                    const points = columns.map((range, index) => {
                        const [high, low] = edges(range, middle, channel);
                        return { x: runLeft + (index + 0.5) * columnWidth, high, low };
                    });
                    const first = points[0];
                    const last = points.at(-1);
                    context.beginPath();
                    context.moveTo(runLeft, first.high);
                    traceCurve(
                        context,
                        points.map(({ x, high }) => [x, high]),
                    );
                    context.lineTo(runRight, last.high);
                    context.lineTo(runRight, last.low);
                    traceCurve(context, points.map(({ x, low }) => [x, low]).reverse());
                    context.lineTo(runLeft, first.low);
                    context.fill();
                });
            });
        } else {
            history.eachPixel(firstSlice, msPerDevicePixel, canvas.width, (x, range) => {
                middles.forEach((middle, channel) => {
                    const [high, low] = edges(range, middle, channel);
                    context.fillRect(x, high, 1, low - high);
                });
            });
        }

        context.fillStyle = colors.head;
        context.fillRect(((bounds.newest - left) / msPerPixel) * scale, 0, 2 * scale, canvas.height);
        drawMarkers(context, scale, left, msPerDevicePixel, { lineTop: top, labeled: true });
        drawOverview(scale, bounds);
    };

    const resize = new ResizeObserver(() => {
        for (const element of [canvas, overview]) {
            const bounds = element.getBoundingClientRect();
            element.width = Math.round(bounds.width * devicePixelRatio);
            element.height = Math.round(bounds.height * devicePixelRatio);
        }
        zoomTo(msPerPixel);
        dirty = true;
    });
    resize.observe(canvas);

    let dragX = null;
    const listeners = {
        pointerdown(event) {
            dragX = event.clientX;
            canvas.setPointerCapture(event.pointerId);
        },
        pointermove(event) {
            if (dragX !== null && !maybeBadgeClick()) {
                pan(dragX - event.clientX);
                dragX = event.clientX;
            }
        },
        pointerup() {
            dragX = null;
        },
        pointercancel() {
            dragX = null;
        },
        wheel(event) {
            event.preventDefault();
            if (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
                pan(event.deltaX || event.deltaY);
            } else {
                const exponent = event.ctrlKey
                    ? Math.max(-MAX_PINCH_DELTA, Math.min(event.deltaY, MAX_PINCH_DELTA)) * PINCH_ZOOM_RATE
                    : event.deltaY * WHEEL_ZOOM_RATE;
                zoom(Math.exp(exponent), following ? undefined : event.offsetX);
            }
        },
    };

    // How far into the view the overview box was grabbed, in milliseconds.
    let grab = null;
    const overviewTime = (event) => overviewLeft + event.offsetX * overviewMsPerPixel;
    const overviewListeners = {
        pointerdown(event) {
            if (!history?.bounds()) {
                return;
            }
            const view = width() * msPerPixel;
            const time = overviewTime(event);
            overview.setPointerCapture(event.pointerId);
            if (time >= start && time <= start + view) {
                grab = time - start;
            } else {
                grab = view / 2;
                if (!maybeBadgeClick()) {
                    moveTo(time - grab);
                }
            }
        },
        pointermove(event) {
            if (grab !== null && !maybeBadgeClick()) {
                moveTo(overviewTime(event) - grab);
            }
        },
        pointerup() {
            grab = null;
        },
        pointercancel() {
            grab = null;
        },
    };
    const unlisten = [
        // First, because the drag listeners read `pressed`.
        listen(canvas, popoverListeners),
        listen(overview, popoverListeners),
        listen(canvas, listeners),
        listen(overview, overviewListeners),
        listen(document, documentListeners),
    ];

    let frameId = requestAnimationFrame(function tick() {
        if (dirty) {
            dirty = false;
            draw();
        }
        frameId = requestAnimationFrame(tick);
    });

    return {
        setHistory(next) {
            history = next;
            zoomTo(msPerPixel);
            dirty = true;
        },
        push(data) {
            history.push(data);
            dirty = true;
        },
        oldest: () => history?.bounds()?.oldest ?? null,
        // Markers are in time order. Null removes the log's lines and badges.
        setMarkers(logType, next) {
            markers[logType] = next;
            if (!next) {
                setPopover(null);
            }
            for (const element of [canvas, overview]) {
                element.style.setProperty('--badges-height', `${badgesHeight()}px`);
            }
            dirty = true;
        },
        closePopover: () => setPopover(null),
        zoomIn: () => zoom(1 / ZOOM_STEP),
        zoomOut: () => zoom(ZOOM_STEP),
        fit: () => zoomTo(Number.POSITIVE_INFINITY),
        resetZoom: () => zoomTo(DEFAULT_MS_PER_PIXEL),
        follow: () => setFollowing(true),
        destroy() {
            cancelAnimationFrame(frameId);
            resize.disconnect();
            for (const remove of unlisten) {
                remove();
            }
        },
    };
}

function connectWaveform(guildId, timeline, onStatus) {
    const url = new URL(`guilds/${guildId}/waveform`, `${window.location.origin}/api/`);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    let socket;
    let retry;
    let closed = false;

    const open = () => {
        onStatus('connecting');
        socket = new WebSocket(url.href);
        socket.binaryType = 'arraybuffer';
        socket.onmessage = ({ data }) => {
            if (typeof data === 'string') {
                timeline.setHistory(createHistory(JSON.parse(data)));
                onStatus('live');
            } else {
                timeline.push(data);
            }
        };
        socket.onclose = () => {
            if (!closed) {
                onStatus('offline');
                retry = setTimeout(open, RETRY_MS);
            }
        };
    };
    open();

    return () => {
        closed = true;
        clearTimeout(retry);
        socket.close();
    };
}

export function waveform() {
    return {
        waveformLogs: { dj: false, members: false },

        markerFieldValue({ channelId, value }) {
            const channel = this.voiceChannelOptions.find((option) => option.channel_id === channelId);
            return channel ? `${channel.name} (${channelId})` : value;
        },
    };
}

document.addEventListener('alpine:init', () => {
    Alpine.directive('waveform', (element, { expression }, { evaluate, evaluateLater, effect, cleanup }) => {
        const emit = (name, detail) => element.dispatchEvent(new CustomEvent(name, { detail }));
        const timeline = createTimeline(
            element,
            evaluate('$refs.overview'),
            (following) => emit('waveform-following', following),
            (zoom) => emit('waveform-zoom', zoom),
            (popover) => emit('waveform-popover', popover),
        );
        const { guildId } = evaluate(expression);
        const disconnect = connectWaveform(guildId, timeline, (status) => emit('waveform-status', status));
        element.timeline = timeline;

        const stops = {};
        const read = evaluateLater(expression);
        effect(() => {
            read(({ logs }) => {
                for (const [logType, enabled] of Object.entries(logs)) {
                    if (enabled && !stops[logType]) {
                        timeline.setMarkers(logType, []);
                        stops[logType] = followLog(guildId, logType, timeline, (message) =>
                            emit('waveform-log-error', { logType, message }),
                        );
                    } else if (!enabled && stops[logType]) {
                        stops[logType]();
                        delete stops[logType];
                        timeline.setMarkers(logType, null);
                        emit('waveform-log-error', { logType, message: '' });
                    }
                }
            });
        });
        cleanup(() => {
            for (const stop of Object.values(stops)) {
                stop();
            }
            disconnect();
            timeline.destroy();
        });
    });
});
