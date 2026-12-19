import Alpine from 'alpinejs';

Alpine.data('chipInput', (read, write, characters) => ({
    chips() {
        return characters ? Array.from(read()) : read();
    },

    store(chips) {
        write(characters ? chips.join('') : chips);
    },

    add(text) {
        const parts = characters ? Array.from(text).filter((symbol) => !/\s/.test(symbol)) : text.split(/[,\s]/);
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

    keydown(event) {
        if (!characters && (event.key === 'Enter' || event.key === ',' || event.key === ' ')) {
            event.preventDefault();
            this.commit(event.target);
        } else if (event.key === 'Backspace' && event.target.value === '') {
            this.remove(this.chips().length - 1);
        }
    },

    paste(event) {
        event.preventDefault();
        this.add(event.clipboardData.getData('text'));
    },
}));
