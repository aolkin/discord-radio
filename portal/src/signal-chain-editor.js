import {
    clamp,
    clone,
    controlsOf,
    describeChanges,
    describeSourceChanges,
    effectNames,
    formatValue,
    formErrors,
    fromPosition,
    isNumber,
    isOff,
    keepOrdered,
    kindOf,
    kinds,
    limitText,
    maxEffects,
    newEffect,
    newSource,
    offErrors,
    readControl,
    roundTo,
    slot,
    sourceKinds,
    sourceLevel,
    sourceName,
    sourceSlot,
    toPosition,
    writeControl,
} from './signal-chain.js';
import { displays } from './signal-chain-displays.js';

const same = (a, b) => (isNumber(a) && isNumber(b) ? Math.abs(a - b) < 1e-9 : a === b);
const nudgeKeys = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: 1, PageDown: -1 };
const knobStart = -135;
const knobEnd = 135;
const faderTicks = [
    [2, '+18'],
    [1, '0 dB'],
    [0.5, '−30'],
    [0, 'off'],
];

function svgPoint(svg, event) {
    const rect = svg.getBoundingClientRect();
    const box = svg.viewBox.baseVal;
    return {
        x: ((event.clientX - rect.left) * box.width) / rect.width,
        y: ((event.clientY - rect.top) * box.height) / rect.height,
    };
}

function point(angle, radius) {
    const radians = (angle * Math.PI) / 180;
    return [30 + radius * Math.sin(radians), 30 - radius * Math.cos(radians)];
}

function arc(from, to, radius) {
    const [x0, y0] = point(from, radius);
    const [x1, y1] = point(to, radius);
    return `M${x0.toFixed(2)},${y0.toFixed(2)} A${radius},${radius} 0 ${to - from > 180 ? 1 : 0} 1 ${x1.toFixed(2)},${y1.toFixed(2)}`;
}

export function signalChainEditor(chain) {
    return {
        chain,
        kinds,
        displays,
        maxEffects,
        addKind: kinds[0].kind,
        hot: null,
        typing: null,
        typed: '',
        drag: null,
        undoStack: [],
        redoStack: [],
        liveDraft: null,
        collapsed: [],

        init() {
            this.$watch('chain.name', () => {
                this.collapsed = [];
                this.typing = null;
                this.drag = null;
                this.hot = null;
                this.undoStack = [];
                this.redoStack = [];
            });
            if (this.chain.live) {
                this.$watch('[chain.draft?.form.sources, chain.draft?.form.effects, chain.draft?.form.bypassed]', () =>
                    this.syncLive(),
                );
            }
        },

        syncLive() {
            const draft = this.chain.draft;
            if (draft !== this.liveDraft) {
                this.liveDraft = draft;
                this.chain.resetLive();
            } else if (draft && this.errors().length === 0) {
                this.chain.syncLive(
                    clone({ sources: draft.form.sources, effects: draft.form.effects, bypassed: draft.form.bypassed }),
                );
            }
        },

        snapshot() {
            return JSON.stringify([this.form().sources, this.form().effects, this.form().bypassed]);
        },

        record() {
            this.undoStack.push(this.snapshot());
            this.redoStack = [];
        },

        restore(from, to) {
            if (from.length > 0) {
                to.push(this.snapshot());
                [this.form().sources, this.form().effects, this.form().bypassed] = JSON.parse(from.pop());
                this.typing = null;
            }
        },

        undo() {
            this.restore(this.undoStack, this.redoStack);
        },

        redo() {
            this.restore(this.redoStack, this.undoStack);
        },

        historyKey(event) {
            const key = event.key.toLowerCase();
            const target = event.target;
            if (
                !(event.ctrlKey || event.metaKey) ||
                (key !== 'z' && key !== 'y') ||
                target instanceof HTMLInputElement ||
                target instanceof HTMLSelectElement
            ) {
                return;
            }
            event.preventDefault();
            if (key === 'y' || event.shiftKey) {
                this.redo();
            } else {
                this.undo();
            }
        },

        form() {
            return this.chain.draft.form;
        },

        kindOf,
        controlsOf,

        isFader(effect, spec) {
            return !spec.onSource && kindOf(effect).faders === true && !spec.onEffect;
        },

        slot,
        sourceKinds,
        sourceLevel,
        sourceName,
        sourceSlot,

        addSource() {
            this.record();
            this.form().sources.push(newSource(sourceKinds[0].kind, this.form().sources));
        },

        removeSource(index) {
            this.record();
            this.typing = null;
            this.form().sources.splice(index, 1);
        },

        setSourceKind(source, kind) {
            if (source.kind !== kind) {
                this.record();
                source.kind = kind;
            }
        },

        value(effect, spec) {
            return readControl(effect, spec);
        },

        label(effect, index) {
            return `${kindOf(effect).name} ${index + 1}`;
        },

        savedValue(effect, spec) {
            const saved = this.chain.draft.saved.effects.find((old) => old.name === effect.name);
            return saved?.kind === effect.kind ? readControl(saved, spec) : undefined;
        },

        assign(effect, spec, value) {
            if (!same(readControl(effect, spec), value)) {
                if (this.drag) {
                    if (!this.drag.recorded) {
                        this.record();
                        this.drag.recorded = true;
                    }
                } else {
                    this.record();
                }
                writeControl(effect, spec, value);
                if (spec.onEffect) {
                    delete effect.restoreMix;
                }
            }
        },

        isOff,

        togglePower(effect) {
            this.record();
            if (isOff(effect)) {
                effect.mix = effect.restoreMix;
                delete effect.restoreMix;
            } else {
                effect.restoreMix = effect.mix > 0 ? effect.mix : 1;
                effect.mix = 0;
            }
        },

        setValue(effect, spec, value) {
            this.assign(effect, spec, clamp(keepOrdered(effect.params, spec, value), spec.min, spec.max));
        },

        canAdd() {
            return this.form().effects.length < maxEffects;
        },

        isCollapsed(index) {
            return this.collapsed[index] === true;
        },

        toggleCollapsed(index) {
            this.collapsed[index] = !this.isCollapsed(index);
        },

        setAllCollapsed(value) {
            this.collapsed = this.form().effects.map(() => value);
        },

        add() {
            if (this.canAdd()) {
                this.record();
                const form = this.form();
                const names = effectNames(form);
                if (names.length >= maxEffects) {
                    delete form.bypassed[Object.keys(form.bypassed)[0]];
                }
                form.effects.push(newEffect(this.addKind, names));
            }
        },

        remove(index) {
            this.record();
            this.typing = null;
            const [{ name, restoreMix, ...entry }] = this.form().effects.splice(index, 1);
            this.form().bypassed[name] = entry;
            this.collapsed.splice(index, 1);
        },

        move(index, direction) {
            const effects = this.form().effects;
            const target = index + direction;
            if (target >= 0 && target < effects.length) {
                this.record();
                this.typing = null;
                [effects[index], effects[target]] = [effects[target], effects[index]];
                const folded = [this.isCollapsed(index), this.isCollapsed(target)];
                this.collapsed[index] = folded[1];
                this.collapsed[target] = folded[0];
            }
        },

        dirty() {
            const { form, saved } = this.chain.draft;
            const fields = (draft) => JSON.stringify([draft.sources, draft.effects, draft.bypassed]);
            return fields(form) !== fields(saved);
        },

        changes() {
            const { saved } = this.chain.draft;
            return [
                ...describeSourceChanges(saved.sources, this.form().sources),
                ...describeChanges(saved.effects, this.form().effects),
            ];
        },

        discard() {
            this.record();
            this.form().sources = clone(this.chain.draft.saved.sources);
            this.form().effects = clone(this.chain.draft.saved.effects);
            this.form().bypassed = clone(this.chain.draft.saved.bypassed);
            this.chain.reviewing = false;
        },

        review() {
            if (!this.saveDisabled()) {
                this.chain.reviewing = true;
                this.chain.focusWhenShown('#chain-apply');
            }
        },

        primary() {
            return this.chain.isNew || !this.chain.reviews ? this.save() : this.review();
        },

        saveAsError() {
            return this.chain.saveAsName === null ? '' : this.chain.saveAsError();
        },

        openSaveAs() {
            if (!this.saveBlocked()) {
                this.chain.openSaveAs();
            }
        },

        async saveAs() {
            if (this.saveAsError() === '' && !this.saveBlocked()) {
                await this.chain.saveAs();
            }
        },

        errors() {
            return formErrors(this.form());
        },

        powerErrors() {
            return offErrors(this.form());
        },

        saveBlocked() {
            return this.errors().length > 0 || this.powerErrors().length > 0;
        },

        isBad(index, spec) {
            const id = slot(index, spec.key);
            return this.errors().some((error) => error.ids.includes(id));
        },

        nameError() {
            const name = this.form().name;
            if (!/^[\w-]+$/.test(name)) {
                return 'Use only letters, digits, - and _.';
            }
            return this.chain.names.includes(name) ? `A signal preset named ${name} already exists.` : '';
        },

        saveDisabled() {
            if (this.chain.saving || this.saveBlocked()) {
                return true;
            }
            if (this.chain.isNew) {
                return this.nameError() !== '';
            }
            return this.chain.isDefault(this.chain.name) || !this.dirty();
        },

        async save() {
            if (!this.saveDisabled()) {
                await this.chain.save();
            }
        },

        step(direction) {
            const names = this.chain.names;
            const index = names.indexOf(this.chain.name);
            this.chain.open(names[(index + direction + names.length) % names.length]);
        },

        knobSvg(effect, spec) {
            const position = toPosition(spec, this.value(effect, spec));
            const angle = knobStart + (knobEnd - knobStart) * position;
            const color = `var(${spec.color})`;
            const [innerX, innerY] = point(angle, 15);
            const [outerX, outerY] = point(angle, 6);
            const filled =
                position > 0.002
                    ? `<path class="chain-knob-value" stroke="${color}" d="${arc(knobStart, angle, 26)}"/>`
                    : '';
            return `<path class="chain-knob-track" d="${arc(knobStart, knobEnd, 26)}"/>${filled}<circle class="chain-knob-face" cx="30" cy="30" r="19"/><line class="chain-knob-pointer" stroke="${color}" x1="${outerX.toFixed(2)}" y1="${outerY.toFixed(2)}" x2="${innerX.toFixed(2)}" y2="${innerY.toFixed(2)}"/>`;
        },

        faderOffset(spec, value) {
            return `calc(6px + (100% - 12px) * ${toPosition(spec, value)})`;
        },

        faderTicks,

        meaning(effect, spec) {
            const value = this.value(effect, spec);
            return isNumber(value) ? spec.meaning(value) : '';
        },

        valueText(effect, spec) {
            const meaning = this.meaning(effect, spec);
            const text = formatValue(spec, this.value(effect, spec));
            return meaning ? `${text}, ${meaning}` : text;
        },

        formatValue,
        limitText,
        toPosition,

        startDrag(event, effect, index, spec) {
            if (event.button !== 0) {
                return;
            }
            event.preventDefault();
            const target = event.currentTarget;
            target.setPointerCapture(event.pointerId);
            target.focus({ preventScroll: true });
            const fader = this.isFader(effect, spec);
            this.drag = {
                effect,
                spec,
                fader,
                target,
                x: event.clientX,
                y: event.clientY,
                position: toPosition(spec, this.value(effect, spec)),
            };
            this.hot = slot(index, spec.key);
            if (fader) {
                this.moveFader(event);
            }
        },

        moveFader(event) {
            const rect = this.drag.target.getBoundingClientRect();
            const position = (rect.bottom - 6 - event.clientY) / (rect.height - 12);
            this.setValue(this.drag.effect, this.drag.spec, fromPosition(this.drag.spec, position));
        },

        displaySvg(effect, index) {
            const prefix = `${index}.`;
            const hot = this.hot?.startsWith(prefix) ? `${effect.kind}.${this.hot.slice(prefix.length)}` : null;
            return displays[effect.kind].draw(effect.params, hot);
        },

        startHandleDrag(event, effect, index) {
            if (event.button !== 0) {
                return;
            }
            const target = event.currentTarget;
            const display = displays[effect.kind];
            const position = svgPoint(target, event);
            const id = event.target.closest('[data-handle]')?.dataset.handle ?? display.pick(position, effect.params);
            if (!id) {
                return;
            }
            event.preventDefault();
            target.setPointerCapture(event.pointerId);
            const key = id.slice(effect.kind.length + 1);
            const spec = controlsOf(effect).find((control) => control.key === key);
            this.drag = {
                effect,
                spec,
                id,
                display,
                target,
                start: { y: position.y, value: this.value(effect, spec) },
            };
            this.hot = slot(index, key);
            this.moveHandle(event);
        },

        moveHandle(event) {
            const { effect, spec, id, display, target, start } = this.drag;
            const position = svgPoint(target, event);
            this.setValue(effect, spec, display.drag(id, position, effect.params, start));
        },

        moveDrag(event) {
            if (!this.drag) {
                return;
            }
            if (this.drag.fader) {
                this.moveFader(event);
                return;
            }
            if (this.drag.display) {
                this.moveHandle(event);
                return;
            }
            const fine = event.shiftKey ? 0.1 : 1;
            const moved = (this.drag.y - event.clientY + (event.clientX - this.drag.x) * 0.5) / 180;
            this.setValue(
                this.drag.effect,
                this.drag.spec,
                fromPosition(this.drag.spec, this.drag.position + moved * fine),
            );
        },

        endDrag() {
            this.drag = null;
            this.hot = null;
        },

        nudge(effect, spec, direction, big) {
            const value = this.value(effect, spec);
            let next = fromPosition(spec, toPosition(spec, value) + direction * (big ? 0.1 : 0.01));
            if (same(next, value)) {
                const current = isNumber(value) ? value : 0;
                next = roundTo(clamp(current + direction * 10 ** -spec.decimals, spec.min, spec.max), spec.decimals);
            }
            this.setValue(effect, spec, next);
        },

        wheel(event, effect, spec) {
            this.nudge(effect, spec, event.deltaY < 0 ? 1 : -1, false);
        },

        resetToSaved(effect, spec) {
            const saved = this.savedValue(effect, spec);
            if (saved !== undefined) {
                this.assign(effect, spec, saved);
            }
        },

        sliderKey(event, effect, index, spec) {
            if (event.key in nudgeKeys) {
                event.preventDefault();
                this.nudge(effect, spec, nudgeKeys[event.key], event.key.startsWith('Page'));
            } else if (event.key === 'Home' || event.key === 'End') {
                event.preventDefault();
                this.setValue(effect, spec, event.key === 'Home' ? spec.min : spec.max);
            } else if (event.key === 'Enter') {
                event.preventDefault();
                this.startTyping(effect, index, spec);
            }
        },

        startTyping(effect, index, spec) {
            this.typed = String(this.value(effect, spec));
            this.typing = slot(index, spec.key);
        },

        finishTyping(effect, index, spec, commit) {
            if (this.typing !== slot(index, spec.key)) {
                return;
            }
            this.typing = null;
            if (commit) {
                const raw = this.typed.trim();
                const value = Number(raw);
                this.assign(effect, spec, raw === '' || Number.isNaN(value) ? '' : value);
            }
        },
    };
}

document.addEventListener('alpine:init', () => {
    Alpine.data('signalChainEditor', signalChainEditor);
});
