import { apiRequest, bodyOrStatus } from './api.js';
import { currentValues, settingsFilledIn, settingsForm, valueLabel } from './game-settings.js';

// Holds a character that a saved game's name cannot.
const hiddenMessagePick = '+hidden-message';

export function channelLabel(channelId, name) {
    return `#${name || channelId}`;
}

const isSameGame = (one, other) => one.channel_id === other.channel_id && one.name === other.name;

const gameUrl = ({ guild_id, channel_id, name }) =>
    `/api/guilds/${guild_id}/messagers/${channel_id}/${encodeURIComponent(name)}`;

export function games() {
    return {
        gameChannels: [],
        gameChannelSelection: '',
        gamePick: '',
        gameTitle: '',
        gameActive: true,
        gamesLoading: false,
        gamesSaving: false,
        editingGame: null,
        placementForm: null,
        settingsEdit: null,
        hiddenMessagePick,
        channelLabel,
        currentValues,
        settingsFilledIn,
        valueLabel,

        gameBindings() {
            return this.messagers.filter((binding) => binding.guild_id === this.route.name);
        },

        runningGameLabel({ name, state, channel_id, channel_name }) {
            const game = state.type === 'Game' ? state.game.name : 'hidden message';
            return `${name} (${game}) in ${channelLabel(channel_id, channel_name)}`;
        },

        async loadGames() {
            const guildId = this.route.name;
            this.gameChannels = [];
            this.resetGameForm();
            this.settingsEdit = null;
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
            this.gamePick = '';
            this.placementForm = null;
            this.gameTitle = '';
            this.gameChannelSelection = '';
            this.gameActive = true;
            this.editingGame = null;
        },

        async loadPickedGame() {
            const name = this.gamePick;
            this.placementForm = null;
            if (name === '' || name === hiddenMessagePick) {
                return;
            }
            try {
                const response = await apiRequest(`/api/games/${name}`, { errorMessage: bodyOrStatus });
                const game = await response.json();
                if (name === this.gamePick) {
                    this.placementForm = settingsForm(game);
                }
            } catch (error) {
                console.error('Error loading game:', error);
                this.showToast(`Failed to load ${name}: ${error.message}`, 'error');
                if (name === this.gamePick) {
                    this.gamePick = '';
                }
            }
        },

        gameHasPlace() {
            return this.gameChannelSelection !== '' && this.gameTitle.trim() !== '';
        },

        // `game` is the part of the request that says what to place.
        async addGame(game, onAdded) {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'adding game',
                request: () =>
                    apiRequest(`/api/guilds/${this.route.name}/messagers`, {
                        method: 'POST',
                        body: {
                            channel_id: this.gameChannelSelection,
                            name: this.gameTitle.trim(),
                            active: this.gameActive,
                            ...game,
                        },
                        errorMessage: bodyOrStatus,
                    }),
                success: 'Game added.',
                failure: 'Failed to add game',
                onSuccess: () => {
                    this.resetGameForm();
                    onAdded?.();
                },
            });
        },

        addPickedGame() {
            const { game, settings } = this.placementForm;
            return this.addGame({ game: game.name, settings });
        },

        async updateGameConfig(binding, config, onSaved) {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'saving game',
                request: () =>
                    apiRequest(gameUrl(binding), { method: 'PATCH', body: { config }, errorMessage: bodyOrStatus }),
                success: 'Game saved.',
                failure: 'Failed to save game',
                onSuccess: onSaved,
            });
        },

        isEditingSettings(binding) {
            return this.settingsEdit !== null && isSameGame(this.settingsEdit.binding, binding);
        },

        editSettings(binding) {
            const { game, settings } = binding.state;
            this.settingsEdit = { binding, ...settingsForm(game, settings) };
        },

        saveSettings() {
            const { binding, settings } = this.settingsEdit;
            return this.updateGameConfig(binding, settings, () => {
                // The next snapshot can be a second away, and the edit form can open before it.
                const saved = this.messagers.find((messager) => isSameGame(messager, binding));
                if (saved) {
                    saved.state.settings = settings;
                }
                this.settingsEdit = null;
            });
        },

        async setGameActive(binding, active) {
            await this.runAction({
                saving: 'gamesSaving',
                label: active ? 'turning game on' : 'turning game off',
                request: () =>
                    apiRequest(gameUrl(binding), { method: 'PATCH', body: { active }, errorMessage: bodyOrStatus }),
                success: active ? 'Game turned on.' : 'Game turned off.',
                failure: active ? 'Failed to turn game on' : 'Failed to turn game off',
            });
        },

        async removeGame(binding) {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'removing game',
                request: () => apiRequest(gameUrl(binding), { method: 'DELETE', errorMessage: bodyOrStatus }),
                success: 'Game removed.',
                failure: 'Failed to remove game',
                onSuccess: () => {
                    if (this.isEditingSettings(binding)) {
                        this.settingsEdit = null;
                    }
                },
            });
        },
    };
}
