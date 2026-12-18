import { apiRequest, bodyOrStatus } from './api.js';

export function channelLabel(channel) {
    const name = `#${channel.name || channel.channel_id}`;
    return channel.thread_name ? `${name} › ${channel.thread_name}` : name;
}

export function games() {
    return {
        gameBindings: [],
        gameChannels: [],
        gameHandlers: [],
        gameChannelSelection: '',
        gameHandlerSelection: '',
        gamesLoading: false,
        gamesSaving: false,
        channelLabel,

        async loadGames() {
            const guildId = this.route.name;
            this.gameBindings = [];
            this.gameChannels = [];
            this.gameHandlers = [];
            this.gameChannelSelection = '';
            this.gameHandlerSelection = '';
            this.gamesLoading = true;
            try {
                await this.refreshGames(guildId);
            } catch (error) {
                console.error('Error loading games:', error);
                this.showToast(`Failed to load games: ${error.message}`, 'error');
            } finally {
                this.gamesLoading = false;
            }
        },

        async refreshGames(guildId = this.route.name) {
            const response = await apiRequest(`/api/guilds/${guildId}/message-handlers`, {
                errorMessage: bodyOrStatus,
            });
            const data = await response.json();
            if (guildId === this.route.name) {
                this.gameBindings = data.bindings;
                this.gameChannels = data.channels;
                this.gameHandlers = data.handlers;
                if (!this.gameHandlers.includes(this.gameHandlerSelection)) {
                    this.gameHandlerSelection = this.gameHandlers[0] ?? '';
                }
            }
        },

        async addGame() {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'adding game',
                request: () =>
                    apiRequest(`/api/guilds/${this.route.name}/message-handlers`, {
                        method: 'POST',
                        body: { channel_id: this.gameChannelSelection, handler: this.gameHandlerSelection },
                        errorMessage: bodyOrStatus,
                    }),
                success: 'Game added.',
                failure: 'Failed to add game',
                onSuccess: () => {
                    this.gameChannelSelection = '';
                    return this.refreshGames();
                },
            });
        },

        async removeGame(binding) {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'removing game',
                request: () =>
                    apiRequest(
                        `/api/guilds/${this.route.name}/message-handlers/${binding.channel_id}/${binding.handler}`,
                        {
                            method: 'DELETE',
                            errorMessage: bodyOrStatus,
                        },
                    ),
                success: 'Game removed.',
                failure: 'Failed to remove game',
                onSuccess: () => this.refreshGames(),
            });
        },

        async resetGame(binding) {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'resetting game',
                request: () =>
                    apiRequest(
                        `/api/guilds/${this.route.name}/message-handlers/${binding.channel_id}/${binding.handler}/reset`,
                        {
                            method: 'POST',
                            errorMessage: bodyOrStatus,
                        },
                    ),
                success: 'Game reset.',
                failure: 'Failed to reset game',
            });
        },
    };
}
