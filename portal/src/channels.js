import { apiRequest, bodyOrStatus, emptyMessage } from './api.js';

export const modals = {
    channelMessage: {
        flag: 'showChannelMessageModal',
        reset: () => ({
            messageGuilds: [],
            selectedGuildId: '',
            sendableChannels: [],
            selectedChannelId: '',
            channelMessageText: '',
            channelMessageTitle: '',
            channelMessageDescription: '',
            channelMessageImage: null,
            channelMessageSpoiler: false,
            channelMessage: emptyMessage(),
        }),
    },
};

export function channels() {
    return {
        // Channel Message state
        showChannelMessageModal: false,
        messageGuilds: [],
        selectedGuildId: '',
        sendableChannels: [],
        channelsLoading: false,
        channelListLoading: false,
        selectedChannelId: '',
        channelMessageText: '',
        channelMessageTitle: '',
        channelMessageDescription: '',
        channelMessageImage: null,
        channelMessageSpoiler: false,
        channelMessageSaving: false,
        channelMessage: emptyMessage(),

        // Channel Message Functions
        async openChannelMessageModal(guildId = '') {
            this.openModal('channelMessage');
            this.channelsLoading = true;

            try {
                const response = await apiRequest('/api/guilds', {
                    errorMessage: bodyOrStatus,
                });

                const data = await response.json();
                this.messageGuilds = data.guilds;
                this.selectedGuildId = guildId;
            } catch (error) {
                console.error('Error loading servers:', error);
                this.showToast(error.message || 'Failed to load servers. Please try again.', 'error');
            } finally {
                this.channelsLoading = false;
            }
            await this.loadSendableChannels();
        },

        async loadSendableChannels() {
            this.sendableChannels = [];
            this.selectedChannelId = '';
            if (!this.selectedGuildId) {
                return;
            }
            const guildId = this.selectedGuildId;
            this.channelListLoading = true;

            try {
                const response = await apiRequest(`/api/guilds/${guildId}/channels`, {
                    errorMessage: bodyOrStatus,
                });

                const data = await response.json();
                if (guildId === this.selectedGuildId) {
                    this.sendableChannels = data.channels;
                }
            } catch (error) {
                console.error('Error loading channels:', error);
                this.showToast(error.message || 'Failed to load channels. Please try again.', 'error');
            } finally {
                this.channelListLoading = false;
            }
        },

        async sendChannelMessage() {
            if (
                !this.channelMessageText &&
                !this.channelMessageTitle &&
                !this.channelMessageDescription &&
                !this.channelMessageImage
            ) {
                this.channelMessage = {
                    type: 'error',
                    text: 'Please provide at least a message, title, description, or image.',
                };
                return;
            }

            const body = new FormData();
            if (this.channelMessageText) {
                body.append('message', this.channelMessageText);
            }
            if (this.channelMessageTitle) {
                body.append('title', this.channelMessageTitle);
            }
            if (this.channelMessageDescription) {
                body.append('description', this.channelMessageDescription);
            }
            if (this.channelMessageImage) {
                body.append('image', this.channelMessageImage);
                body.append('spoiler', String(this.channelMessageSpoiler));
            }

            await this.runAction({
                saving: 'channelMessageSaving',
                label: 'sending message',
                request: () =>
                    apiRequest(`/api/guilds/${this.selectedGuildId}/channels/${this.selectedChannelId}/send`, {
                        method: 'POST',
                        body,
                        errorMessage: bodyOrStatus,
                    }),
                onSuccess: () => {
                    this.channelMessageText = '';
                    this.channelMessageTitle = '';
                    this.channelMessageDescription = '';
                    this.channelMessageImage = null;
                    this.channelMessageSpoiler = false;
                    this.$refs.channelMessageImageInput.value = '';
                },
                success: 'Message sent successfully!',
                failure: 'Failed to send message',
            });
        },
    };
}
