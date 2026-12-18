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
            channelMessageImage: '',
            channelMessageFilename: '',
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
        channelMessageImage: '',
        channelMessageFilename: '',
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

        pickChannelMessageImage() {
            this.openFileBrowser({
                mode: 'file',
                prefix: 'images/',
                onSelect: (key) => {
                    this.channelMessageImage = key;
                    this.channelMessageFilename = key.split('/').pop();
                },
            });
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

            const body = {};
            if (this.channelMessageText) {
                body.message = this.channelMessageText;
            }
            if (this.channelMessageTitle) {
                body.title = this.channelMessageTitle;
            }
            if (this.channelMessageDescription) {
                body.description = this.channelMessageDescription;
            }
            if (this.channelMessageImage) {
                body.image = this.channelMessageImage;
                body.filename = this.channelMessageFilename;
                body.spoiler = this.channelMessageSpoiler;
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
                    this.channelMessageImage = '';
                    this.channelMessageFilename = '';
                    this.channelMessageSpoiler = false;
                },
                success: 'Message sent successfully!',
                failure: 'Failed to send message',
            });
        },
    };
}
