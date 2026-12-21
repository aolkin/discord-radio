import { apiRequest, bodyOrStatus } from './api.js';

export function channelLabel(channelId, name) {
    return `#${name || channelId}`;
}

export function games() {
    return {
        gameChannels: [],
        gameChannelSelection: '',
        gameType: '',
        gameName: '',
        gameActive: true,
        gamesLoading: false,
        gamesSaving: false,
        editingGame: null,
        channelLabel,

        gameBindings() {
            return this.messagers.filter((binding) => binding.guild_id === this.route.name);
        },

        async loadGames() {
            const guildId = this.route.name;
            this.gameChannels = [];
            this.resetGameForm();
            this.gamesLoading = true;
            try {
                const response = await apiRequest(`/api/guilds/${guildId}/channels`, {
                    errorMessage: bodyOrStatus,
                });
                const data = await response.json();
                if (guildId === this.route.name) {
                    this.gameChannels = data.channels;
                }
            } catch (error) {
                console.error('Error loading channels:', error);
                this.showToast(`Failed to load channels: ${error.message}`, 'error');
            } finally {
                this.gamesLoading = false;
            }
        },

        resetGameForm() {
            this.gameType = '';
            this.gameName = '';
            this.gameChannelSelection = '';
            this.gameActive = true;
            this.editingGame = null;
        },

        gameConfig(fields) {
            const config = {};
            for (const [key, value] of Object.entries(fields)) {
                if (value !== '') {
                    config[key] = value;
                }
            }
            return config;
        },

        async addGame(type, fields, onAdded) {
            const config = this.gameConfig(fields);
            await this.runAction({
                saving: 'gamesSaving',
                label: 'adding game',
                request: () =>
                    apiRequest(`/api/guilds/${this.route.name}/messagers`, {
                        method: 'POST',
                        body: {
                            channel_id: this.gameChannelSelection,
                            name: this.gameName,
                            handler: { type, config },
                            active: this.gameActive,
                        },
                        errorMessage: bodyOrStatus,
                    }),
                success: 'Game added.',
                failure: 'Failed to add game',
                onSuccess: () => {
                    this.resetGameForm();
                    onAdded();
                },
            });
        },

        async updateGameConfig(fields, onSaved) {
            const binding = this.editingGame;
            await this.runAction({
                saving: 'gamesSaving',
                label: 'saving game',
                request: () =>
                    apiRequest(
                        `/api/guilds/${this.route.name}/messagers/${binding.channel_id}/${encodeURIComponent(binding.name)}`,
                        {
                            method: 'PATCH',
                            body: { config: this.gameConfig(fields) },
                            errorMessage: bodyOrStatus,
                        },
                    ),
                success: 'Game saved.',
                failure: 'Failed to save game',
                onSuccess: () => {
                    this.resetGameForm();
                    onSaved();
                },
            });
        },

        async setGameActive(binding, active) {
            await this.runAction({
                saving: 'gamesSaving',
                label: active ? 'activating game' : 'deactivating game',
                request: () =>
                    apiRequest(
                        `/api/guilds/${this.route.name}/messagers/${binding.channel_id}/${encodeURIComponent(binding.name)}`,
                        {
                            method: 'PATCH',
                            body: { active },
                            errorMessage: bodyOrStatus,
                        },
                    ),
                success: active ? 'Game activated.' : 'Game deactivated.',
                failure: active ? 'Failed to activate game' : 'Failed to deactivate game',
            });
        },

        async removeGame(binding) {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'removing game',
                request: () =>
                    apiRequest(
                        `/api/guilds/${this.route.name}/messagers/${binding.channel_id}/${encodeURIComponent(binding.name)}`,
                        {
                            method: 'DELETE',
                            errorMessage: bodyOrStatus,
                        },
                    ),
                success: 'Game removed.',
                failure: 'Failed to remove game',
            });
        },
    };
}
