import { apiRequest, bodyOrStatus } from './api.js';
import { conversationModes, dialogueValues, withStepLabels } from './dialogues.js';
import { currentValues, settingLabel, settingsFilledIn, startingSettings } from './game-settings.js';

const hiddenMessagePick = '+hidden-message';

export function channelLabel(channelId, name) {
    return `#${name || channelId}`;
}

const isSameGame = (one, other) => one.channel_id === other.channel_id && one.name === other.name;

const gameUrl = ({ guild_id, channel_id, name }) =>
    `/api/guilds/${guild_id}/messagers/${channel_id}/${encodeURIComponent(name)}`;

const definitionOf = (state) => state.game ?? state.definition;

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
        conversationModes,

        gameValues({ state }) {
            const values = state.type === 'Dialogue' ? dialogueValues : currentValues;
            return values(state, this.guildChoices);
        },

        gameProblem({ state: { type, definition, latest_error } }) {
            const { problem } = latest_error;
            return type === 'Dialogue' ? withStepLabels(definition.steps, problem) : problem;
        },

        gameBindings() {
            return this.messagers.filter((binding) => binding.guild_id === this.route.name);
        },

        runningGameLabel({ name, state, channel_id, channel_name }) {
            const kind = definitionOf(state)?.name ?? state.type;
            return `${name} (${kind}) in ${channelLabel(channel_id, channel_name)}`;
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
            const pick = this.gamePick;
            this.placementForm = null;
            if (pick === '' || pick === hiddenMessagePick) {
                return;
            }
            try {
                const response = await apiRequest(`/api/${pick}`, { errorMessage: bodyOrStatus });
                const definition = await response.json();
                if (pick === this.gamePick) {
                    this.placementForm = {
                        definition,
                        settings: startingSettings(definition),
                        ...(pick.startsWith('dialogues/') && { mode: 'shared' }),
                    };
                }
            } catch (error) {
                console.error(`Error loading ${pick}:`, error);
                this.showToast(`Failed to load ${pick.split('/')[1]}: ${error.message}`, 'error');
                if (pick === this.gamePick) {
                    this.gamePick = '';
                }
            }
        },

        gameHasPlace() {
            return this.gameChannelSelection !== '' && this.gameTitle.trim() !== '';
        },

        async addGame(route, game, onAdded) {
            const name = this.gameTitle.trim();
            await this.runAction({
                saving: 'gamesSaving',
                label: 'adding game',
                request: () =>
                    apiRequest(`/api/guilds/${this.route.name}/${route}`, {
                        method: 'POST',
                        body: {
                            channel_id: this.gameChannelSelection,
                            name,
                            active: this.gameActive,
                            ...game,
                        },
                        errorMessage: bodyOrStatus,
                    }),
                success: `${name} added.`,
                failure: `Failed to add ${name}`,
                onSuccess: () => {
                    this.resetGameForm();
                    onAdded?.();
                },
            });
        },

        addPickedGame() {
            const { definition, settings, mode } = this.placementForm;
            return mode
                ? this.addGame('messagers/dialogue', { dialogue: definition.name, settings, mode })
                : this.addGame('messagers/rules-game', { game: definition.name, settings });
        },

        async updateGameConfig(binding, config, onSaved) {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'saving game',
                request: () =>
                    apiRequest(gameUrl(binding), { method: 'PATCH', body: { config }, errorMessage: bodyOrStatus }),
                success: `${binding.name} saved.`,
                failure: `Failed to save ${binding.name}`,
                onSuccess: onSaved,
            });
        },

        isEditingSettings(binding) {
            return this.settingsEdit !== null && isSameGame(this.settingsEdit.binding, binding);
        },

        editSettings(binding) {
            const { settings, mode } = binding.state;
            this.settingsEdit = {
                binding,
                definition: definitionOf(binding.state),
                settings: JSON.parse(JSON.stringify(settings)),
                mode,
            };
        },

        saveSettings() {
            const { binding, settings, mode } = this.settingsEdit;
            return this.updateGameConfig(binding, mode ? { settings, mode } : settings, () => {
                const saved = this.messagers.find((messager) => isSameGame(messager, binding));
                Object.assign(saved.state.settings, settings);
                saved.state.mode = mode;
                this.settingsEdit = null;
            });
        },

        async setGameActive(binding, active) {
            await this.runAction({
                saving: 'gamesSaving',
                label: active ? 'activating game' : 'deactivating game',
                request: () =>
                    apiRequest(gameUrl(binding), { method: 'PATCH', body: { active }, errorMessage: bodyOrStatus }),
                success: active ? `${binding.name} activated.` : `${binding.name} deactivated.`,
                failure: active ? `Failed to activate ${binding.name}` : `Failed to deactivate ${binding.name}`,
            });
        },

        async removeGame(binding) {
            await this.runAction({
                saving: 'gamesSaving',
                label: 'removing game',
                request: () => apiRequest(gameUrl(binding), { method: 'DELETE', errorMessage: bodyOrStatus }),
                success: `${binding.name} removed.`,
                failure: `Failed to remove ${binding.name}`,
                onSuccess: () => {
                    if (this.isEditingSettings(binding)) {
                        this.settingsEdit = null;
                    }
                },
            });
        },
    };
}
