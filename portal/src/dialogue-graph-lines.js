import { headHeight, nodeWidth } from './dialogue-graph-layout.js';
import { clamp } from './signal-chain.js';

const arrowLength = 9;
const arrowSpacing = 11;
const lane = 12;
const bulge = 36;

// The sides are 1 for the right and -1 for the left.
export function linkSides(from, to) {
    const distance = to.x - from.x;
    const apart = nodeWidth + 2 * arrowLength;
    return { leaves: distance <= -apart ? -1 : 1, enters: distance >= apart ? -1 : 1 };
}

export const sideX = ({ x }, side) => (side === 1 ? x + nodeWidth : x);

function clearHeight(y, column) {
    const isClear = (at) => column.every((node) => at <= node.y - lane || at >= node.y + node.height + lane);
    return [y, ...column.flatMap((node) => [node.y - lane, node.y + node.height + lane])]
        .filter(isClear)
        .reduce((best, at) => (Math.abs(at - y) < Math.abs(best - y) ? at : best));
}

const isWithin = ({ x, y }, node, margin) =>
    x > node.x - margin && x < node.x + nodeWidth + margin && y > node.y - margin && y < node.y + node.height + margin;

const samples = Array.from({ length: 39 }, (_, index) => (index + 1) / 40);

const curvePoints = (from, to) =>
    samples.map((t) => ({
        x: from.x + (to.x - from.x) * (1.5 * t * (1 - t) + t ** 3),
        y: from.y + (to.y - from.y) * t * t * (3 - 2 * t),
    }));

// The points where a line passes above or below the nodes that stand in its way.
function detours(start, end, nodes) {
    const direction = Math.sign(end.x - start.x);
    const isPast = (a, b) => direction * (a - b) > 0;
    const between = nodes
        .filter(({ x }) => x < Math.max(start.x, end.x) && x + nodeWidth > Math.min(start.x, end.x))
        .sort((a, b) => direction * (a.x - b.x));
    const points = [];
    let last = start;
    for (const { x } of between) {
        const [near, far] = direction === 1 ? [x, x + nodeWidth] : [x + nodeWidth, x];
        const starts = isPast(near, last.x);
        const ends = isPast(end.x, far);
        if (!isPast(far, last.x) || !(starts || ends)) {
            continue;
        }
        const column = between.filter((node) => Math.abs(node.x - x) < nodeWidth);
        if (!curvePoints(last, end).some((at) => column.some((node) => isWithin(at, node, lane)))) {
            continue;
        }
        const straight = last.y + ((end.y - last.y) * (x + nodeWidth / 2 - last.x)) / (end.x - last.x);
        const y = clearHeight(starts && ends ? straight : (starts ? end : last).y, column);
        points.push(...(starts ? [{ x: near, y }] : []), ...(ends ? [{ x: far, y }] : []));
        last = points.at(-1);
    }
    return points;
}

function curve(from, to) {
    const reach = (to.x - from.x) / 2;
    return `C${from.x + reach},${from.y} ${to.x - reach},${to.y} ${to.x},${to.y}`;
}

export function freeLine(from, to) {
    return `M${from.x},${from.y}${curve(from, to)}`;
}

// The height at which a line from `start` to the node `to` is past the nodes that stand close beside `start`.
function turnHeight(start, to, side, nodes) {
    const down = to.y > start.y;
    const past = (node) => (down ? node.y + node.height + lane : node.y - lane);
    const passed = nodes
        .filter(({ x }) => x > start.x && x < side + bulge)
        .map(past)
        .filter((y) => (down ? y > start.y && y <= to.y : y < start.y && y >= to.y + to.height));
    return Math[down ? 'max' : 'min'](start.y, ...passed);
}

// How many points of a line lie behind nodes. The line goes from `from` to the height `y`, then bends out to `reach`.
function hiddenPoints(from, to, y, reach, nodes) {
    const points = samples.flatMap((t) => [
        { x: from.x + lane, y: from.y + (y - from.y) * t },
        {
            x: (1 - t) ** 3 * from.x + 3 * t * (1 - t) * reach + t ** 3 * to.x,
            y: y + (to.y - y) * t * t * (3 - 2 * t),
        },
    ]);
    return points.filter((at) => nodes.some((node) => isWithin(at, node, 0))).length;
}

// A line that leaves and enters on the right. It has no direction, so it can be drawn from either end.
function sideLine(link, start, end, nodes) {
    const side = Math.max(start.x, end.x);
    const [best] = [
        { from: start, to: end, y: start.y },
        { from: start, to: end, y: turnHeight(start, link.to, side, nodes) },
        { from: end, to: start, y: turnHeight(end, link.from, side, nodes) },
    ]
        .map((way) => {
            const [top, low] = [way.y, way.to.y].sort((a, b) => a - b);
            const passed = nodes
                .filter((node) => node.y > top && node.y + node.height < low && node.x < side + bulge)
                .map((node) => node.x + nodeWidth + lane - side);
            // The curve reaches 3/4 of the way to its control points, and less near its ends.
            const reach = side + Math.max(bulge + Math.min(30, (low - top) / 12), ...passed.map((by) => by / 0.6));
            return { ...way, reach, hidden: hiddenPoints(way.from, way.to, way.y, reach, nodes) };
        })
        .sort((a, b) => a.hidden - b.hidden);
    const { from, to, y, reach } = best;
    const x = from.x + lane;
    const bend = clamp((y - from.y) / 2, -lane, lane);
    const turn = bend === 0 ? '' : `Q${x},${from.y} ${x},${from.y + bend}V${y - bend}Q${x},${y} ${x + lane},${y}`;
    return `M${from.x},${from.y}${turn}C${reach},${y} ${reach},${to.y} ${to.x},${to.y}`;
}

function drawLink(link, nodes) {
    const { start, tip, sides } = link;
    const end = { x: tip.x + sides.enters * arrowLength, y: tip.y };
    const arrow = `M${tip.x},${tip.y}L${end.x},${tip.y - 5}V${tip.y + 5}Z`;
    if (sides.leaves === sides.enters) {
        return { line: sideLine(link, start, end, nodes), arrow };
    }
    const points = [start, ...detours(start, end, nodes), end];
    return {
        line: `M${start.x},${start.y}${points
            .slice(1)
            .map((to, index) => curve(points[index], to))
            .join('')}`,
        arrow,
    };
}

// Takes `{ from, to, y }` per link: two nodes, and the height of the row that the line leaves from.
export function drawLinks(links, nodes) {
    const drawn = links.map((link) => {
        const sides = linkSides(link.from, link.to);
        return { ...link, sides, start: { x: sideX(link.from, sides.leaves), y: link.y } };
    });
    return drawn.map((link) => {
        const { to, sides } = link;
        const entering = drawn
            .filter((other) => other.to === to && other.sides.enters === sides.enters)
            .sort((a, b) => a.start.y - b.start.y);
        const spacing = Math.min(arrowSpacing, (headHeight - 20) / entering.length);
        const y = to.y + headHeight / 2 + (entering.indexOf(link) - (entering.length - 1) / 2) * spacing;
        return { ...link, ...drawLink({ ...link, tip: { x: sideX(to, sides.enters), y } }, nodes) };
    });
}
