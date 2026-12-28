export const nodeWidth = 190;
export const headHeight = 74;
export const startHeight = 18;
export const rowHeight = 26;

const columnGap = 90;
const rowGap = 34;
const clearance = 16;
const margin = 24;

const bottom = ({ y, height }) => y + height;

// The nearest place, from `x` and `y` in the given direction, where a node is at least `gap` away from every other.
export function freeSpot(nodes, { x, y, height }, gap = clearance, [right, down] = [0, 1]) {
    const covered = nodes.find(
        (node) => Math.abs(node.x - x) < nodeWidth + gap && node.y < y + height + gap && y < bottom(node) + gap,
    );
    if (!covered) {
        return { x, y, height };
    }
    const past =
        right === 0
            ? { x, y: down === 1 ? bottom(covered) + rowGap : covered.y - height - rowGap }
            : { x: covered.x + right * (nodeWidth + rowGap), y };
    return freeSpot(nodes, { ...past, height }, gap, [right, down]);
}

// Takes `{ height, position, next }` per node, with `next` the indexes of the nodes it leads to.
export function placeNodes(nodes) {
    const spots = nodes.map(() => undefined);
    const taken = () => spots.filter(Boolean);
    const queue = [...nodes.keys()]
        .filter((index) => nodes[index].position)
        .sort((a, b) => nodes[a].position.y - nodes[b].position.y);
    for (const index of queue) {
        const { position, height } = nodes[index];
        const spot = { x: Math.max(0, position.x), y: Math.max(0, position.y), height };
        spots[index] = freeSpot(taken(), spot, 0);
    }

    const place = (index, x, y) => {
        if (!spots[index]) {
            spots[index] = freeSpot(taken(), { x, y, height: nodes[index].height });
            queue.push(index);
        }
    };
    const placeFollowing = () => {
        while (queue.length > 0) {
            const from = queue.shift();
            for (const index of nodes[from].next) {
                place(index, spots[from].x + nodeWidth + columnGap, spots[from].y);
            }
        }
    };

    placeFollowing();
    for (const index of nodes.keys()) {
        place(index, margin, Math.max(margin, ...taken().map((spot) => bottom(spot) + rowGap)));
        placeFollowing();
    }
    return spots;
}
