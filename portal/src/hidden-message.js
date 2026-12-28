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

const filledIn = (fields) => Object.fromEntries(Object.entries(fields).filter(([, value]) => value !== ''));

export function hiddenMessage() {
    return {
        hiddenMessageForm: hiddenMessageForm(),

        submitHiddenMessage() {
            const config = filledIn(this.hiddenMessageForm);
            if (this.editingGame) {
                return this.updateGameConfig(this.editingGame, config, () => this.cancelGameEdit());
            }
            return this.addGame('messagers', { handler: { type: 'HiddenMessage', config } }, () => {
                this.hiddenMessageForm = hiddenMessageForm();
            });
        },

        editHiddenMessage(binding) {
            this.editingGame = binding;
            this.placementForm = null;
            this.gamePick = this.hiddenMessagePick;
            this.hiddenMessageForm = { ...hiddenMessageForm(), ...binding.state.config };
        },

        cancelGameEdit() {
            this.resetGameForm();
            this.hiddenMessageForm = hiddenMessageForm();
        },
    };
}
