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

        addHiddenMessage() {
            return this.addGame('HiddenMessage', this.hiddenMessageForm, () => {
                this.hiddenMessageForm = hiddenMessageForm();
            });
        },
    };
}
