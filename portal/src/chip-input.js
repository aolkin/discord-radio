import Alpine from 'alpinejs';

Alpine.data('chipInput', (read, write, characters, options) => ({
    open: false,
    anchor: -1,
    head: -1,
    past: [],
    future: [],

    choices() {
        return options().filter((option) => option !== '');
    },

    pick(option, input) {
        this.add(option);
        input.focus();
    },

    chips() {
        return characters ? Array.from(read()) : read();
    },

    put(chips) {
        write(characters ? chips.join('') : chips);
    },

    store(chips) {
        this.past.push(this.chips());
        this.future = [];
        this.put(chips);
    },

    travel(from, to) {
        const chips = from.pop();
        if (chips !== undefined) {
            to.push(this.chips());
            this.put(chips);
        }
        this.clearSelection();
    },

    add(text) {
        const parts = characters ? Array.from(text).filter((symbol) => !/\s/.test(symbol)) : text.split(/\s/);
        this.store([...this.chips(), ...parts.filter((part) => part !== '')]);
    },

    remove(index) {
        this.store(this.chips().filter((_, position) => position !== index));
    },

    commit(input) {
        this.add(input.value);
        input.value = '';
    },

    input(event) {
        if (characters) {
            this.commit(event.target);
        }
    },

    selected(index) {
        return Math.min(this.anchor, this.head) <= index && index <= Math.max(this.anchor, this.head);
    },

    select(anchor, head) {
        this.anchor = anchor;
        this.head = head;
    },

    clearSelection() {
        this.select(-1, -1);
    },

    selection() {
        return this.chips().filter((_, index) => this.selected(index));
    },

    removeSelection() {
        this.store(this.chips().filter((_, index) => !this.selected(index)));
        this.clearSelection();
    },

    copy(event, cut) {
        if (this.anchor < 0) {
            return;
        }
        event.preventDefault();
        event.clipboardData.setData('text/plain', this.selection().join(characters ? '' : ' '));
        if (cut) {
            this.removeSelection();
        }
    },

    navigate(event) {
        const { key, shiftKey, target } = event;
        const last = this.chips().length - 1;
        if (this.anchor < 0) {
            const atStart = target.selectionStart === 0 && target.selectionEnd === 0;
            if (key === 'ArrowLeft' && atStart && last >= 0) {
                this.select(last, last);
            } else if ((event.metaKey || event.ctrlKey) && key === 'a' && target.value === '' && last >= 0) {
                this.select(0, last);
            } else {
                return false;
            }
        } else if (key === 'ArrowLeft') {
            const head = Math.max(this.head - 1, 0);
            this.select(shiftKey ? this.anchor : head, head);
        } else if (key === 'ArrowRight') {
            const head = Math.min(this.head + 1, last);
            if (this.head === last && !shiftKey) {
                this.clearSelection();
            } else {
                this.select(shiftKey ? this.anchor : head, head);
            }
        } else if (key === 'Backspace' || key === 'Delete') {
            this.removeSelection();
        } else {
            return false;
        }
        event.preventDefault();
        return true;
    },

    keydown(event) {
        if (event.key === 'Escape') {
            this.open = false;
        }
        if (this.navigate(event)) {
            return;
        }
        const modified = event.metaKey || event.ctrlKey;
        if (modified && event.key.toLowerCase() === 'z') {
            event.preventDefault();
            if (event.shiftKey) {
                this.travel(this.future, this.past);
            } else {
                this.travel(this.past, this.future);
            }
            return;
        }
        if (!modified && (event.key.length === 1 || event.key === 'Enter')) {
            this.clearSelection();
        }
        if (!characters && (event.key === 'Enter' || event.key === ' ')) {
            event.preventDefault();
            this.commit(event.target);
        } else if (event.key === 'Backspace' && event.target.value === '') {
            this.remove(this.chips().length - 1);
        }
    },

    paste(event) {
        event.preventDefault();
        if (this.anchor >= 0) {
            this.removeSelection();
        }
        this.add(event.clipboardData.getData('text'));
    },
}));
