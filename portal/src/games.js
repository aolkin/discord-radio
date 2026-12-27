import { apiRequest, bodyOrStatus } from './api.js';
import { currentValues, settingLabel, settingsFilledIn, startingSettings } from './game-settings.js';

const hiddenMessagePick = '+hidden-message';

export function channelLabel(channelId, name) {
    return `#${name || channelId}`;
}

const isSameGame = (one, other) => one.channel_id === other.channel_id && one.name === other.name;

const gameUrl = ({ guild_id, channel_id, name }) =>
    `/api/guilds/${guild_id}/messagers/${channel_id}/${encodeURIComponent(name)}`;

const noGuildChoices = () => ({ role: [], channel: [], emoji: [] });

async function loadGuildList(guildId, path, list = path) {
    const response = await apiRequest(`/api/guilds/${guildId}/${path}`, { errorMessage: bodyOrStatus });
    return (await response.json())[list];
}

export function games() {
    return {
        gameChannels: [],
        guildChoices: noGuildChoices(),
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
        settingLabel,
        settingsFilledIn,

        gameValues({ state }) {
            return currentValues(state, this.guildChoices);
        },

        gameBindings() {
            return this.messagers.filter((binding) => binding.guild_id === this.route.name);
        },

        runningGameLabel({ name, state, channel_id, channel_name }) {
            const game = state.type === 'Game' ? state.game.name : state.type;
            return `${name} (${game}) in ${channelLabel(channel_id, channel_name)}`;
        },

        async loadGames() {
            const guildId = this.route.name;
            this.gameChannels = [];
            this.guildChoices = noGuildChoices();
            this.resetGameForm();
            this.settingsEdit = null;
            this.gamesLoading = true;
            try {
                const [channels, voiceChannels, roles, emojis] = await Promise.all([
                    loadGuildList(guildId, 'channels'),
                    loadGuildList(guildId, 'voice-channels', 'channels'),
                    loadGuildList(guildId, 'roles'),
                    loadGuildList(guildId, 'emojis'),
                ]);
                if (guildId === this.route.name) {
                    this.gameChannels = channels;
                    this.guildChoices = {
                        role: roles.map(({ role_id, name }) => ({ value: role_id, label: name })),
                        channel: [
                            ...channels.map(({ channel_id, name }) => ({ value: channel_id, label: `#${name}` })),
                            ...voiceChannels.map(({ channel_id, name }) => ({
                                value: channel_id,
                                label: `${name} (voice)`,
                            })),
                        ],
                        emoji: emojis.map(({ emoji, name }) => ({ value: emoji, label: `:${name}:` })),
                    };
                }
            } catch (error) {
                console.error('Error loading the channels, roles and emoji:', error);
                this.showToast(`Failed to load the channels, roles and emoji: ${error.message}`, 'error');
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
            if (!this.gameNames.includes(name)) {
                return;
            }
            try {
                const response = await apiRequest(`/api/games/${name}`, { errorMessage: bodyOrStatus });
                const game = await response.json();
                if (name === this.gamePick) {
                    this.placementForm = { game, settings: startingSettings(game) };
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

        async addGame(route, game, onAdded) {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'adding game',
                request: () =>
                    apiRequest(`/api/guilds/${this.route.name}/${route}`, {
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
            return this.addGame('messagers/rules-game', { game: game.name, settings });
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
            this.settingsEdit = { binding, game, settings: JSON.parse(JSON.stringify(settings)) };
        },

        saveSettings() {
            const { binding, settings } = this.settingsEdit;
            await this.runAction({
                saving: 'gamesSaving',
                label: 'saving game',
                request: () =>
                    apiRequest(gameUrl(binding), {
                        method: 'PATCH',
                        body: { config: settings },
                        errorMessage: bodyOrStatus,
                    }),
                success: 'Game saved.',
                failure: 'Failed to save game',
                onSuccess: () => {
                    // The next snapshot can be a second away, and the edit form can open before it.
                    const saved = this.messagers.find((messager) => isSameGame(messager, binding));
                    if (saved) {
                        Object.assign(saved.state.settings, settings);
                    }
                    this.settingsEdit = null;
                },
            });
        },

        async setGameActive(binding, active) {
            await this.runAction({
                saving: 'gamesSaving',
                label: active ? 'activating game' : 'deactivating game',
                request: () =>
                    apiRequest(gameUrl(binding), { method: 'PATCH', body: { active }, errorMessage: bodyOrStatus }),
                success: active ? 'Game activated.' : 'Game deactivated.',
                failure: active ? 'Failed to activate game' : 'Failed to deactivate game',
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
