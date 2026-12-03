import { apiRequest } from './api.js';
import { newItem, registryEditor } from './registry-editor.js';
import { clone, liveEdits } from './signal-chain.js';

export const signalPresetForms = () => ({
    signalPresetSetting: 'manual',
    signalPresetName: '',
    signalPresetFade: null,
    signalPresetDuration: null,
});

const kind = 'signal-presets';

const presetEditor = registryEditor({
    path: '/api/signal-presets',
    prefix: 'preset',
    flagsDefaults: true,
    nameInput: 'chain-new-name',
    list: 'presets',
    kind,
    label: 'signal preset',
    toForm: (name, preset) => ({ name, sources: clone(preset.sources ?? []), effects: clone(preset.effects ?? []) }),
    toBody: (form) => ({ sources: clone(form.sources), effects: clone(form.effects) }),
    blankForm: () => ({ name: '', sources: [], effects: [] }),
});

export function signalPresets() {
    return {
        ...presetEditor.state(),
        ...presetEditor.methods,
        ...signalPresetForms(),
        signalPresetSaving: false,
        liveSent: {},

        resetLive() {
            this.liveSent = {};
        },

        liveEditFailed(guildId) {
            delete this.liveSent[guildId];
        },

        syncLive(effects) {
            const sent = {};
            for (const guild of this.presetChain().liveGuilds) {
                const before = this.liveSent[guild.guild_id] ?? guild.signal_preset.parameters.effects ?? [];
                const edits = liveEdits(before, effects);
                const delivered = edits.length === 0 || this.sendLiveEdits(guild.guild_id, edits);
                sent[guild.guild_id] = delivered ? clone(effects) : before;
            }
            this.liveSent = sent;
        },

        presetChain() {
            const app = this;
            return {
                get active() {
                    return app.route.kind === kind;
                },
                get name() {
                    return app.route.name;
                },
                get draft() {
                    return app.route.kind === kind && !app.presetEditorLoading
                        ? app.drafts[kind][app.route.name]
                        : undefined;
                },
                get isNew() {
                    return app.route.name === newItem;
                },
                get liveGuilds() {
                    return app.route.kind === kind && app.route.name !== newItem
                        ? app.guilds.filter((guild) => guild.signal_preset.name === app.route.name)
                        : [];
                },
                syncLive: (effects) => app.syncLive(effects),
                resetLive: () => app.resetLive(),
                guildName: (guildId) => app.guildName(guildId),
                get saving() {
                    return app.presetEditorSaving;
                },
                get names() {
                    return app.presets;
                },
                get reviewing() {
                    return app.draftReviewing;
                },
                set reviewing(value) {
                    app.draftReviewing = value;
                },
                get saveAsName() {
                    return app.saveAsName;
                },
                set saveAsName(value) {
                    app.saveAsName = value;
                },
                focusWhenShown: (selector) => app.focusWhenShown(selector),
                openSaveAs: () => app.openSaveAs(kind),
                saveAsError: () => app.saveAsError(kind),
                saveAs: () => app.saveAs(kind),
                isDefault: (name) => app.isDefault(kind, name),
                open: (name) => app.openItem(kind, name),
                save: () => app.applyDraft(kind),
            };
        },

        async changeSignalPreset() {
            const body = {
                tier: this.signalPresetSetting,
                preset: this.signalPresetName || null,
            };

            if (body.preset && this.signalPresetFade !== null && this.signalPresetFade !== '') {
                body.fade_duration = Number.parseFloat(this.signalPresetFade);
            }
            if (body.preset && this.signalPresetDuration !== null && this.signalPresetDuration !== '') {
                body.duration = Number.parseFloat(this.signalPresetDuration);
            }

            await this.runAction({
                saving: 'signalPresetSaving',
                label: 'changing signal preset',
                request: () =>
                    apiRequest(`/api/guilds/${this.route.name}/dj/signal-preset`, {
                        method: 'POST',
                        body,
                    }),
                success: 'Signal preset changed successfully!',
                failure: 'Failed to change signal preset',
            });
        },
    };
}
