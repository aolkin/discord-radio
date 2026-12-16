import { apiRequest, bodyOrStatus, emptyMessage } from './api.js';

export const modals = {
    botProfile: {
        flag: 'showBotProfileModal',
        reset: () => botProfileForms(),
    },
};

const noResets = () => ({ nick: false, avatar: false, banner: false });

export const botProfileForms = () => ({
    botProfileMessage: emptyMessage(),
    botProfileForm: { nick: '', avatar: '', banner: '', reset: noResets() },
});

export function botProfile() {
    return {
        showBotProfileModal: false,
        botProfileGuildId: null,
        botProfileLoading: false,
        botProfileSaving: false,
        botProfileCurrent: { nick: null, avatar_url: null, banner_url: null },
        ...botProfileForms(),

        openBotProfileModal(guildId) {
            this.openModal('botProfile');
            return this.loadBotProfile(guildId);
        },

        async loadBotProfile(guildId) {
            this.botProfileGuildId = guildId;
            this.botProfileLoading = true;
            try {
                const response = await apiRequest(`/api/guilds/${guildId}/bot-profile`, {
                    errorMessage: bodyOrStatus,
                });
                const current = await response.json();
                if (guildId === this.botProfileGuildId) {
                    this.botProfileCurrent = current;
                    this.botProfileForm.nick = current.nick || '';
                }
            } catch (error) {
                console.error('Failed to load bot profile:', error);
                this.showToast(`Failed to load the current profile: ${error.message}`, 'error');
            } finally {
                this.botProfileLoading = false;
            }
        },

        pickBotProfileImage(field) {
            this.openFileBrowser({
                mode: 'file',
                prefix: 'images/',
                onSelect: (key) => {
                    this.botProfileForm[field] = `s3://${key}`;
                    this.botProfileForm.reset[field] = false;
                },
            });
        },

        resetBotProfileField(field) {
            this.botProfileForm.reset[field] = true;
            this.botProfileForm[field] = '';
        },

        async saveBotProfile() {
            const body = {};
            const { reset } = this.botProfileForm;
            if (reset.nick) {
                body.nick = null;
            } else if (this.botProfileForm.nick !== (this.botProfileCurrent.nick || '')) {
                body.nick = this.botProfileForm.nick;
            }
            for (const field of ['avatar', 'banner']) {
                if (reset[field]) {
                    body[field] = null;
                } else if (this.botProfileForm[field]) {
                    body[field] = this.botProfileForm[field];
                }
            }
            if (Object.keys(body).length === 0) {
                this.botProfileMessage = { text: 'Nothing changed', type: 'error' };
                return;
            }

            await this.runAction({
                saving: 'botProfileSaving',
                label: 'saving bot profile',
                request: () =>
                    apiRequest(`/api/guilds/${this.botProfileGuildId}/bot-profile`, {
                        method: 'PUT',
                        body,
                        errorMessage: bodyOrStatus,
                    }),
                onSuccess: async () => {
                    this.botProfileForm.avatar = '';
                    this.botProfileForm.banner = '';
                    this.botProfileForm.reset = noResets();
                    await this.loadBotProfile(this.botProfileGuildId);
                },
                success: 'Profile saved',
                failure: 'Failed to save the profile',
            });
        },
    };
}
