const hiddenMessageForm = () => ({
    message: '',
    mode: 'letters',
    present: '',
    absent: '',
    already_guessed: '',
    obfuscation: '',
    cooldown: '',
    prize: '',
});

export function hiddenMessage() {
    return {
        hiddenMessageForm: hiddenMessageForm(),

        submitHiddenMessage() {
            const done = () => {
                this.hiddenMessageForm = hiddenMessageForm();
            };
            if (this.editingGame) {
                return this.updateGameConfig(this.hiddenMessageForm, done);
            }
            return this.addGame('HiddenMessage', this.hiddenMessageForm, done);
        },

        editHiddenMessage(binding) {
            this.editingGame = binding;
            this.gameType = 'HiddenMessage';
            this.hiddenMessageForm = { ...hiddenMessageForm(), ...binding.state.settings.config };
        },

        cancelGameEdit() {
            this.resetGameForm();
            this.hiddenMessageForm = hiddenMessageForm();
        },
    };
}
