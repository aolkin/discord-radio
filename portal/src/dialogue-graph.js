import { addStep, exits } from './dialogue-editor-steps.js';
import { freeSpot, headHeight, nodeWidth, placeNodes, rowHeight, startHeight } from './dialogue-graph-layout.js';
import { drawLinks, freeLine, linkSides, sideX } from './dialogue-graph-lines.js';
import { clamp } from './signal-chain.js';

const viewKey = 'dialogue-view';
const zooms = [0.4, 0.55, 0.75, 1, 1.25];
const room = 80;
const dragDistance = 5;
const edge = 40;
const keyDistance = 10;
const arrowKeys = { ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0] };

const headOf = (index) => headHeight + (index === 0 ? startHeight : 0);

const heightOf = (step, index) => headOf(index) + Math.max(1, exits(step).length) * rowHeight;

function placeSteps({ steps }) {
    const indexes = new Map(steps.map(({ id }, index) => [id, index]));
    return placeNodes(
        steps.map((step, index) => ({
            height: heightOf(step, index),
            position: step.position,
            next: exits(step)
                .map(({ exit }) => indexes.get(exit.goto))
                .filter((next) => next !== undefined),
        })),
    );
}

function keepPositions(form) {
    for (const [index, { x, y }] of placeSteps(form).entries()) {
        form.steps[index].position = { x, y };
    }
}

function moveStep(form, step, { x, y }) {
    keepPositions(form);
    step.position = { x: Math.max(0, Math.round(x)), y: Math.max(0, Math.round(y)) };
}

function addStepAt(form, { x, y }) {
    const spots = placeSteps(form);
    const id = addStep(form);
    const step = form.steps.at(-1);
    const spot = freeSpot(spots, { x, y: y - headHeight / 2, height: heightOf(step, spots.length) });
    moveStep(form, step, spot);
    return id;
}

// How far to scroll per frame when a drag is at `at` between `start` and `end`.
const edgeSpeed = (at, start, end) =>
    clamp(Math.min(0, at - start - edge) + Math.max(0, at - end + edge), -edge, edge) / 4;

const joined = (links, part) => links.map((link) => link[part]).join('');

function drawGraph(form, picked, drag) {
    const moving = drag?.moved ? drag : {};
    const nodes = placeSteps(form).map((spot, index) => {
        const step = form.steps[index];
        return { step, ...spot, ...(moving.step === step && moving.at) };
    });
    const links = [];
    let pulled = '';
    for (const [index, node] of nodes.entries()) {
        node.rows = exits(node.step).map(({ exit, place }, row) => {
            const y = node.y + headOf(index) + (row + 0.5) * rowHeight;
            const to = nodes.find(({ step }) => step.id === exit.goto);
            if (moving.exit === exit) {
                const side = moving.at.x < node.x + nodeWidth / 2 ? -1 : 1;
                pulled = freeLine({ x: sideX(node, side), y }, moving.at);
                return { exit, place, side };
            }
            if (to) {
                links.push({ from: node, to, y });
            }
            return { exit, place, side: to ? linkSides(node, to).leaves : 1 };
        });
    }
    const drawn = drawLinks(links, nodes);
    const near = drawn.filter(({ from, to }) => from.step === picked || to.step === picked);
    const far = drawn.filter((link) => !near.includes(link));
    return {
        nodes,
        lines: [joined(far, 'line'), joined(near, 'line')],
        arrows: [joined(far, 'arrow'), joined(near, 'arrow')],
        pulled,
        width: Math.max(drag?.canvas.width ?? 0, ...nodes.map(({ x }) => x + nodeWidth + room)),
        height: Math.max(drag?.canvas.height ?? 0, ...nodes.map(({ y, height }) => y + height + room)),
    };
}

const dialogueGraph = () => ({
    graph: { nodes: [], lines: [], arrows: [], pulled: '', width: 0, height: 0 },
    zoom: 1,
    drag: null,

    init() {
        this.$watch('route.name', () => this.$refs.area.scrollTo(0, 0));
    },

    drawGraph() {
        this.graph = drawGraph(this.dialogueForm, this.pickedDialogueStep(), this.drag);
    },

    canvasStyle() {
        return {
            '--node-width': `${nodeWidth}px`,
            '--row-height': `${rowHeight}px`,
            '--start-height': `${startHeight}px`,
            '--zoom': this.zoom,
            width: `max(${this.graph.width}px, ${100 / this.zoom}%)`,
            height: `max(${this.graph.height}px, ${100 / this.zoom}%)`,
            transform: `scale(${this.zoom})`,
        };
    },

    headHeight: headOf,

    canZoom(by) {
        return zooms[zooms.indexOf(this.zoom) + by] !== undefined;
    },

    zoomBy(by) {
        const { area } = this.$refs;
        const { zoom } = this;
        this.zoom = zooms[zooms.indexOf(zoom) + by];
        const centred = (scroll, size) => ((scroll + size / 2) * this.zoom) / zoom - size / 2;
        const left = centred(area.scrollLeft, area.clientWidth);
        const top = centred(area.scrollTop, area.clientHeight);
        this.$nextTick(() => area.scrollTo(left, top));
    },

    pointAt({ clientX, clientY }) {
        const { left, top } = this.$refs.canvas.getBoundingClientRect();
        return { x: (clientX - left) / this.zoom, y: (clientY - top) / this.zoom };
    },

    stepUnder({ clientX, clientY }) {
        const id = document.elementFromPoint(clientX, clientY)?.closest('.graph-node')?.id;
        return this.graph.nodes.find(({ step }) => this.nodeId(step) === id)?.step;
    },

    // Drags the node, the exit if one is given, or the view if neither is.
    startDrag(event, node = null, exit = null) {
        if (event.button !== 0 || this.drag) {
            return;
        }
        const target = event.currentTarget;
        target.setPointerCapture(event.pointerId);
        const { scrollLeft, scrollTop } = this.$refs.area;
        const at = this.pointAt(event);
        this.drag = {
            target,
            event,
            canvas: this.graph,
            from: { x: event.clientX + scrollLeft, y: event.clientY + scrollTop },
            view: node === null,
            step: exit ? null : node?.step,
            exit,
            held: node && !exit ? { x: at.x - node.x, y: at.y - node.y } : { x: 0, y: 0 },
            at,
            moved: false,
            over: null,
        };
        this.scrollAtEdge(this.drag);
    },

    startViewDrag(event) {
        if (event.pointerType === 'mouse') {
            this.startDrag(event);
        }
    },

    moveDrag(event) {
        const { drag } = this;
        if (drag?.event.pointerId !== event.pointerId) {
            return;
        }
        drag.event = event;
        // A smaller canvas would scroll the view away from the pointer.
        drag.canvas = this.graph;
        const { area } = this.$refs;
        const x = drag.from.x - event.clientX;
        const y = drag.from.y - event.clientY;
        drag.moved ||= Math.hypot(x - area.scrollLeft, y - area.scrollTop) > dragDistance;
        if (!drag.moved) {
            return;
        }
        if (drag.view) {
            area.scrollTo(x, y);
            return;
        }
        const point = this.pointAt(event);
        drag.at = { x: Math.max(0, point.x - drag.held.x), y: Math.max(0, point.y - drag.held.y) };
        drag.over = drag.exit && this.stepUnder(event);
    },

    scrollDrag() {
        if (this.drag) {
            this.moveDrag(this.drag.event);
        }
    },

    scrollAtEdge(drag) {
        if (this.drag !== drag) {
            return;
        }
        if (drag.moved && !drag.view) {
            const { area } = this.$refs;
            const { left, right, top, bottom } = area.getBoundingClientRect();
            const { clientX, clientY } = drag.event;
            area.scrollBy(
                edgeSpeed(clientX, left, right),
                edgeSpeed(clientY, Math.max(top, 0), Math.min(bottom, window.innerHeight)),
            );
        }
        requestAnimationFrame(() => this.scrollAtEdge(drag));
    },

    endDrag(event) {
        const { drag } = this;
        if (drag?.event.pointerId !== event.pointerId) {
            return;
        }
        this.moveDrag(event);
        this.drag = null;
        if (!drag.moved || drag.view) {
            return;
        }
        if (drag.step) {
            moveStep(this.dialogueForm, drag.step, drag.at);
            return;
        }
        const under = document.elementFromPoint(event.clientX, event.clientY);
        if (drag.target.contains(under) || !this.$refs.area.contains(under)) {
            return;
        }
        const next = this.stepUnder(event);
        if (next) {
            drag.exit.goto = next.id;
        } else {
            drag.exit.goto = addStepAt(this.dialogueForm, drag.at);
            this.focusNewDialogueStep();
        }
    },

    cancelDrag() {
        this.drag = null;
    },

    keyNode(event, { step, x, y, height }) {
        const direction = arrowKeys[event.key];
        if (!direction || event.altKey || event.ctrlKey || event.metaKey) {
            return;
        }
        event.preventDefault();
        const others = this.graph.nodes.filter((node) => node.step !== step);
        const [right, down] = direction;
        const to = { x: Math.max(0, x + right * keyDistance), y: Math.max(0, y + down * keyDistance), height };
        const spot = freeSpot(others, to, 0, direction);
        if (spot.x >= 0 && spot.y >= 0) {
            moveStep(this.dialogueForm, step, spot);
            this.showWhenDrawn(this.nodeId(step));
        }
    },

    isArranged() {
        return this.dialogueForm.steps.every(({ position }) => position === undefined);
    },

    arrangeGraph() {
        for (const step of this.dialogueForm.steps) {
            delete step.position;
        }
    },
});

export function dialogueGraphState() {
    return {
        dialogueView: localStorage.getItem(viewKey) === 'graph' ? 'graph' : 'list',
        lastPickedStep: null,
        dialogueGraph,

        keepDialogueView() {
            localStorage.setItem(viewKey, this.dialogueView);
        },

        nodeId(step) {
            return `graph-node-${this.gameRowKey(step)}`;
        },

        stepNameId(step) {
            return `step-name-${this.gameRowKey(step)}`;
        },

        showWhenDrawn(id) {
            this.$nextTick(() => document.getElementById(id).scrollIntoView({ block: 'nearest', inline: 'nearest' }));
        },

        pickDialogueStep(step) {
            this.lastPickedStep = step;
            this.showWhenDrawn(this.stepNameId(step));
        },

        pickNewDialogueStep(step) {
            this.lastPickedStep = step;
            if (this.dialogueView === 'graph') {
                this.showWhenDrawn(this.nodeId(step));
            }
        },

        pickedDialogueStep() {
            const { steps } = this.dialogueForm;
            return steps.find((step) => step === this.lastPickedStep) ?? steps[0];
        },
    };
}
