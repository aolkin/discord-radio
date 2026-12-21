const hiddenMessageForm = () => ({
    message: '',
    mode: 'letters',
    present: '',
    absent: '',
    already_guessed: '',
    obfuscation: '',
    ephemeral: true,
    cooldown: '',
});

export function hiddenMessage() {
    return {
        hiddenMessageForm: hiddenMessageForm(),

        addHiddenMessage() {
            return this.addGame('HiddenMessage', this.hiddenMessageForm, () => {
                this.hiddenMessageForm = hiddenMessageForm();
            });
        },
    };
}
