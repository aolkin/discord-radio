import { apiRequest, bodyOrStatus } from './api.js';
import {
    blankRow,
    convertObject,
    fieldFromServer,
    fieldToServer,
    optionalSeconds,
    optionalText,
    presetText,
    ttsEncodingField,
} from './form-fields.js';
import { registryEditor } from './registry-editor.js';

const kind = 'schedules';

const viewerZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

const frequencies = ['yearly', 'monthly', 'weekly', 'daily', 'hourly', 'minutely', 'secondly'];

const units = {
    yearly: 'year',
    monthly: 'month',
    weekly: 'week',
    daily: 'day',
    hourly: 'hour',
    minutely: 'minute',
    secondly: 'second',
};

const weekdays = [
    { code: 'MO', label: 'Mon' },
    { code: 'TU', label: 'Tue' },
    { code: 'WE', label: 'Wed' },
    { code: 'TH', label: 'Thu' },
    { code: 'FR', label: 'Fri' },
    { code: 'SA', label: 'Sat' },
    { code: 'SU', label: 'Sun' },
];

const ruleFields = [
    { key: 'start', label: 'Start', type: 'datetime' },
    { key: 'repeat', label: 'Repeats', type: 'select', options: ['once', ...frequencies], default: 'once' },
    { key: 'interval', label: 'Every', type: 'number', step: 1, min: 1, default: 1 },
    { key: 'count', label: 'Times', type: 'number', step: 1, min: 1, optional: true },
    { key: 'until', label: 'Until', type: 'datetime', optional: true },
];

const partField = (key, label, placeholder) => ({ ...optionalText(key, label), placeholder });

const partFields = [
    partField('BYDAY', 'Weekdays', 'MO,WE or -1FR'),
    partField('BYMONTHDAY', 'Days of month', '1,15'),
    partField('BYMONTH', 'Months', '1,7'),
    partField('BYYEARDAY', 'Days of year', '1,100'),
    partField('BYWEEKNO', 'Weeks of year', '1,52'),
    partField('BYHOUR', 'Hours', '9,17'),
    partField('BYMINUTE', 'Minutes', '0,30'),
    partField('BYSECOND', 'Seconds', '0'),
    partField('BYSETPOS', 'Positions in set', '-1'),
    partField('WKST', 'Week start', 'MO'),
];

const partKeys = partFields.map((field) => field.key);

const tier = { key: 'tier', label: 'Tier', type: 'select', options: ['manual', 'override'], default: 'manual' };
const volume = { key: 'volume', label: 'Volume', type: 'number', step: 'any', min: 0, optional: true };
const playlistOption = (label, blankLabel) => ({
    key: 'playlist',
    label,
    type: 'select',
    optional: true,
    blankLabel,
    options: (app) => app.playlists,
});

const quoted = (text) => `"${text}"`;

const djCommandTypes = {
    set_config: {
        label: 'Set DJ config',
        fields: [{ key: 'config', label: 'DJ config', type: 'select', options: (app) => app.djConfigs }],
        summary: (command) => `Set DJ config ${command.config}`,
    },
    advance: {
        label: 'Advance',
        fields: [playlistOption('Playlist', 'From DJ config')],
        summary: (command) => (command.playlist ? `Advance to playlist ${command.playlist}` : 'Advance'),
    },
    tts_message: {
        label: 'Say a TTS message',
        fields: [
            { key: 'message', label: 'Message', type: 'text' },
            volume,
            { key: 'loops', label: 'Loops', type: 'number', step: 1, min: 0, optional: true },
            { ...ttsEncodingField, optional: true },
            playlistOption('Defaults from playlist', 'None'),
        ],
        summary: (command) => `Say ${quoted(command.message)}`,
    },
    play_track: {
        label: 'Play a track',
        fields: [
            { key: 'filename', label: 'File', type: 'text' },
            volume,
            optionalSeconds('start_position', 'Start Position (s)'),
            optionalSeconds('duration', 'Duration (s)'),
        ],
        summary: (command) => `Play ${command.filename}`,
    },
    force_idle: {
        label: 'Go idle',
        fields: [presetText('signal_preset', 'Signal Preset', true), optionalSeconds('duration', 'Duration (s)')],
        summary: (command) => (command.signal_preset ? `Go idle with ${command.signal_preset}` : 'Go idle'),
    },
    set_signal_preset: {
        label: 'Set signal preset',
        fields: [
            tier,
            presetText('preset', 'Signal Preset', true),
            optionalSeconds('fade_duration', 'Fade Duration (s)'),
            optionalSeconds('duration', 'Duration (s)'),
        ],
        summary: (command) =>
            command.preset
                ? `Set ${command.tier} signal preset ${command.preset}`
                : `Clear ${command.tier} signal preset`,
    },
    set_channel_status: {
        label: 'Set channel status',
        fields: [
            tier,
            {
                key: 'status',
                label: 'Status',
                type: 'select',
                options: ['fixed', 'unmanaged'],
                optional: true,
                blankLabel: 'Clear',
            },
            optionalText('text', 'Text'),
            optionalSeconds('duration', 'Duration (s)'),
        ],
        summary: (command) =>
            ({
                fixed: `Set ${command.tier} channel status ${quoted(command.text)}`,
                unmanaged: `Leave ${command.tier} channel status unmanaged`,
                '': `Clear ${command.tier} channel status`,
            })[command.status],
        fromServer: ({ status, ...command }) =>
            typeof status === 'string'
                ? { ...command, status }
                : { ...command, status: status && 'fixed', text: status?.fixed },
        toServer: ({ status, text, ...command }) => ({
            ...command,
            status: status === 'fixed' ? { fixed: text } : status,
        }),
    },
};

const channelField = (label, channels) => ({
    key: 'channel_id',
    label,
    type: 'select',
    options: (app) => channels(app).map(({ channel_id, name }) => ({ value: channel_id, label: name })),
});

const commandTypes = {
    ...djCommandTypes,
    send_message: {
        label: 'Send a message',
        fields: [
            channelField('Channel', (app) => app.scheduleTextChannels),
            { key: 'content', label: 'Message', type: 'text' },
        ],
        summary: (command) => `Send ${quoted(command.content)} to channel ${command.channel_id}`,
    },
    voice_channel: {
        label: 'Voice channel',
        fields: [
            {
                ...channelField('Channel', (app) => app.scheduleVoiceChannels),
                optional: true,
                blankLabel: 'None (leave voice)',
            },
        ],
        summary: (command) => (command.channel_id ? `Join voice channel ${command.channel_id}` : 'Leave voice'),
    },
};

const commandTypeOptions = Object.entries(commandTypes).map(([value, { label }]) => ({ value, label }));

function commandFromServer(wrapped) {
    const [[group, inner]] = Object.entries(wrapped);
    const { type, ...command } = group === 'dj' ? inner : { type: group, ...inner };
    const spec = commandTypes[type];
    return { type, ...convertObject(spec.fields, spec.fromServer?.(command) ?? command, fieldFromServer) };
}

function commandToServer({ type, ...command }) {
    const spec = commandTypes[type];
    const converted = convertObject(spec.fields, command, fieldToServer);
    const body = spec.toServer?.(converted) ?? converted;
    return type in djCommandTypes ? { dj: { type, ...body } } : { [type]: body };
}

const blankCommand = (type) => ({ type, ...blankRow(commandTypes[type].fields) });

const isSet = (value) => value !== '' && value !== null;

const formatters = new Map();

function wallParts(epoch, zone) {
    if (!formatters.has(zone)) {
        formatters.set(
            zone,
            new Intl.DateTimeFormat('en-US', {
                timeZone: zone,
                hourCycle: 'h23',
                year: 'numeric',
                month: 'numeric',
                day: 'numeric',
                hour: 'numeric',
                minute: 'numeric',
                second: 'numeric',
            }),
        );
    }
    const parts = Object.fromEntries(
        formatters
            .get(zone)
            .formatToParts(epoch)
            .map(({ type, value }) => [type, Number(value)]),
    );
    return Date.UTC(parts.year, parts.month - 1, parts.day, parts.hour, parts.minute, parts.second);
}

function zonedEpoch(wall, zone) {
    const offset = (epoch) => wallParts(epoch, zone) - epoch;
    return wall - offset(wall - offset(wall));
}

const inputFromWall = (wall) => new Date(wall).toISOString().slice(0, 19).replace(/:00$/, '');

const wallFromInput = (input) => Date.parse(`${input.length === 16 ? `${input}:00` : input}Z`);

const compactFromInput = (input) => inputFromWall(wallFromInput(input)).replaceAll(/[-:]/g, '').padEnd(15, '0');

const compactFromWall = (wall) => compactFromInput(inputFromWall(wall));

const wallFromCompact = (text) =>
    Date.UTC(
        Number(text.slice(0, 4)),
        Number(text.slice(4, 6)) - 1,
        Number(text.slice(6, 8)),
        Number(text.slice(9, 11)),
        Number(text.slice(11, 13)),
        Number(text.slice(13, 15)),
    );

function ruleParts(trigger, until) {
    if (trigger.repeat === 'once') {
        return ['FREQ=DAILY', 'COUNT=1'];
    }
    return [
        `FREQ=${trigger.repeat.toUpperCase()}`,
        trigger.until && `UNTIL=${until(trigger.until)}Z`,
        isSet(trigger.count) && `COUNT=${trigger.count}`,
        trigger.interval !== 1 && `INTERVAL=${trigger.interval}`,
        ...partKeys
            .filter((key) => trigger.parts[key] !== '')
            .map((key) => `${key}=${trigger.parts[key].replaceAll(/\s/g, '').toUpperCase()}`),
    ].filter(Boolean);
}

function ruleText(trigger, zone) {
    const start = compactFromInput(trigger.start);
    const dtstart = zone === 'UTC' ? `DTSTART:${start}Z` : `DTSTART;TZID=${zone}:${start}`;
    const until = (input) => compactFromWall(zonedEpoch(wallFromInput(input), zone));
    return `${dtstart}\nRRULE:${ruleParts(trigger, until).join(';')}`;
}

function dropFilledParts(parts, frequency, start) {
    const date = new Date(start);
    const filled = {
        BYHOUR: [frequencies.indexOf(frequency) < 4, date.getUTCHours()],
        BYMINUTE: [frequencies.indexOf(frequency) < 5, date.getUTCMinutes()],
        BYSECOND: [frequencies.indexOf(frequency) < 6, date.getUTCSeconds()],
    };
    if (!parts.BYWEEKNO && !parts.BYYEARDAY && !parts.BYDAY) {
        filled.BYMONTHDAY = [frequency === 'yearly' || frequency === 'monthly', date.getUTCDate()];
        filled.BYMONTH = [frequency === 'yearly', date.getUTCMonth() + 1];
    }
    return Object.fromEntries(
        Object.entries(parts).filter(([key, value]) => !(filled[key]?.[0] && value === String(filled[key][1]))),
    );
}

function triggerFromServer({ rrule, command }) {
    const lines = rrule.split('\n');
    const [, zone, startText, zulu] = /^DTSTART(?:;TZID=([^:]+))?:(\d{8}T\d{6})(Z?)$/.exec(
        lines.find((line) => line.startsWith('DTSTART')),
    );
    const timezone = zulu ? 'UTC' : zone;
    const start = wallFromCompact(startText);
    const { FREQ, UNTIL, COUNT, INTERVAL, ...rest } = Object.fromEntries(
        lines
            .find((line) => line.startsWith('RRULE:'))
            .slice(6)
            .split(';')
            .map((part) => part.split('=')),
    );
    const repeat = FREQ.toLowerCase();
    const parts = dropFilledParts(rest, repeat, start);
    const trigger = {
        start: inputFromWall(start),
        repeat,
        interval: Number(INTERVAL ?? 1),
        count: COUNT ? Number(COUNT) : '',
        until: UNTIL ? inputFromWall(wallParts(wallFromCompact(UNTIL), timezone)) : '',
        parts: Object.fromEntries(partKeys.map((key) => [key, parts[key] ?? ''])),
        command: commandFromServer(command),
    };
    if (
        repeat === 'daily' &&
        trigger.count === 1 &&
        trigger.interval === 1 &&
        !trigger.until &&
        partKeys.every((key) => trigger.parts[key] === '')
    ) {
        Object.assign(trigger, { repeat: 'once', count: '' });
    }
    return { timezone, trigger };
}

function blankTrigger(zone) {
    const hour = 3600 * 1000;
    const wall = Math.ceil(wallParts(Date.now(), zone) / hour) * hour;
    return {
        start: inputFromWall(wall),
        repeat: 'once',
        interval: 1,
        count: '',
        until: '',
        parts: Object.fromEntries(partKeys.map((key) => [key, ''])),
        command: blankCommand('advance'),
    };
}

function toForm(name, schedule) {
    const triggers = schedule.triggers.map(triggerFromServer);
    return {
        name,
        timezone: triggers[0]?.timezone ?? viewerZone,
        triggers: triggers.map(({ trigger }) => trigger),
    };
}

function toBody(form) {
    return {
        triggers: form.triggers.map((trigger) => ({
            rrule: ruleText(trigger, form.timezone),
            command: commandToServer(trigger.command),
        })),
    };
}

function blankForm() {
    return { name: '', timezone: viewerZone, triggers: [] };
}

const timezoneField = { key: 'timezone', label: 'Time Zone', type: 'text' };

function triggerBlocks(trigger, index) {
    const title = `Trigger ${index + 1}: ${commandTypes[trigger.command.type].summary(trigger.command)}`;
    return [
        { row: trigger, fields: ruleFields, title, path: ['triggers', index] },
        { row: trigger.parts, fields: partFields, title: `${title} (rule parts)`, path: ['triggers', index, 'parts'] },
        {
            row: trigger.command,
            fields: commandTypes[trigger.command.type].fields,
            title: `${title} (action)`,
            path: ['triggers', index, 'command'],
        },
    ];
}

function blocks(form) {
    return [
        { row: form, fields: [timezoneField], label: '', path: [] },
        ...form.triggers.flatMap((trigger, index) => triggerBlocks(trigger, index)),
    ];
}

const pendingRuns = new Set();

const shownRuns = new WeakMap();

let shownOrder = [];

const timeFormat = (zone) =>
    new Intl.DateTimeFormat(undefined, {
        timeZone: zone,
        hourCycle: 'h23',
        weekday: 'short',
        day: 'numeric',
        month: 'short',
        year: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
    });

function dayLabel(code) {
    const match = /^([+-]?\d*)(MO|TU|WE|TH|FR|SA|SU)$/.exec(code);
    if (!match) {
        return code;
    }
    const label = weekdays.find((weekday) => weekday.code === match[2]).label;
    return { '': label, '-1': `last ${label}` }[match[1]] ?? `${label} #${match[1]}`;
}

function ruleSummary(trigger) {
    if (trigger.repeat === 'once') {
        return 'Once';
    }
    const unit = units[trigger.repeat];
    const every = trigger.interval === 1 ? `Every ${unit}` : `Every ${trigger.interval} ${unit}s`;
    const days = trigger.parts.BYDAY.split(',').filter(Boolean).map(dayLabel);
    return [
        days.length > 0 ? `${every} on ${days.join(', ')}` : every,
        ...partFields
            .filter((field) => field.key !== 'BYDAY' && trigger.parts[field.key] !== '')
            .map((field) => `${field.label.toLowerCase()} ${trigger.parts[field.key]}`),
        isSet(trigger.count) && `${trigger.count} times`,
        trigger.until && `until ${trigger.until.replace('T', ' ')}`,
    ]
        .filter(Boolean)
        .join(', ');
}

const scheduleEditor = registryEditor({
    path: '/api/schedules',
    prefix: 'schedule',
    nameInput: 'schedule-editor-name',
    list: 'schedules',
    kind,
    label: 'schedule',
    toForm,
    toBody,
    blankForm,
    blocks,
});

export function schedules() {
    return {
        ...scheduleEditor.state(),
        ...scheduleEditor.methods,
        scheduleChannelGuild: '',
        scheduleTextChannels: [],
        scheduleVoiceChannels: [],
        scheduleOpenTrigger: null,
        scheduleRuns: {},
        scheduleRunsTimer: null,
        schedulePartFields: partFields,
        scheduleWeekdays: weekdays,
        scheduleCommandTypes: commandTypeOptions,
        scheduleAllZones: Intl.supportedValuesOf('timeZone'),

        async loadScheduleChannels() {
            const guildId = this.scheduleChannelGuild;
            const [text, voice] = guildId
                ? await Promise.all(
                      ['channels', 'voice-channels'].map(async (path) => {
                          const response = await apiRequest(`/api/guilds/${guildId}/${path}`, {
                              errorMessage: bodyOrStatus,
                          });
                          return (await response.json()).channels;
                      }),
                  ).catch((error) => {
                      this.showToast(`Failed to load channels: ${error.message}`, 'error');
                      return [[], []];
                  })
                : [[], []];
            this.scheduleTextChannels = text;
            this.scheduleVoiceChannels = voice;
        },

        scheduleRuleFields(trigger) {
            return trigger.repeat === 'once' ? ruleFields.slice(0, 2) : ruleFields;
        },

        scheduleZoneShortcuts() {
            return [...new Set([this.scheduleForm.timezone, viewerZone, 'UTC'])];
        },

        scheduleCommandFields(trigger) {
            return commandTypes[trigger.command.type].fields;
        },

        setScheduleCommandType(trigger, type) {
            trigger.command = blankCommand(type);
        },

        scheduleRuleTexts() {
            return this.scheduleForm.triggers.map((trigger, index) =>
                this.scheduleTriggerInvalid(index) ? null : ruleText(trigger, this.scheduleForm.timezone),
            );
        },

        watchScheduleRuns() {
            const now = this.currentTime;
            const rules = this.scheduleRuleTexts().filter(
                (rule) =>
                    rule !== null &&
                    !pendingRuns.has(rule) &&
                    (this.scheduleRuns[rule] === undefined || Date.parse(this.scheduleRuns[rule]) <= now),
            );
            clearTimeout(this.scheduleRunsTimer);
            if (rules.length > 0) {
                this.scheduleRunsTimer = setTimeout(() => this.loadScheduleRuns(rules), 300);
            }
        },

        async loadScheduleRuns(rules) {
            for (const rule of rules) {
                pendingRuns.add(rule);
            }
            try {
                const response = await apiRequest('/api/schedule-runs', {
                    method: 'POST',
                    body: rules,
                    errorMessage: bodyOrStatus,
                });
                const runs = await response.json();
                rules.forEach((rule, index) => {
                    this.scheduleRuns[rule] = runs[index];
                });
            } catch (error) {
                console.error('Failed to load next runs:', error);
                this.showToast(`Failed to load next runs: ${error.message}`, 'error');
                for (const rule of rules) {
                    this.scheduleRuns[rule] = null;
                }
            } finally {
                for (const rule of rules) {
                    pendingRuns.delete(rule);
                }
            }
        },

        scheduleLines() {
            const rules = this.scheduleRuleTexts();
            const lines = this.scheduleForm.triggers.map((trigger, index) => {
                const run = rules[index] === null ? null : this.scheduleRuns[rules[index]];
                if (run !== undefined) {
                    shownRuns.set(trigger, run && Date.parse(run));
                }
                return { trigger, index, next: shownRuns.get(trigger) };
            });
            if (this.scheduleOpenTrigger === null) {
                shownOrder = lines
                    .toSorted((a, b) => (a.next ?? Number.POSITIVE_INFINITY) - (b.next ?? Number.POSITIVE_INFINITY))
                    .map((line) => line.trigger);
            }
            const position = (line) => {
                const found = shownOrder.indexOf(line.trigger);
                return found === -1 ? shownOrder.length + line.index : found;
            };
            return lines.toSorted((a, b) => position(a) - position(b));
        },

        scheduleWhen(line) {
            if (line.next === undefined) {
                return 'Loading...';
            }
            if (line.next === null) {
                return 'No upcoming run';
            }
            return timeFormat(this.scheduleForm.timezone).format(line.next);
        },

        scheduleViewerWhen(line) {
            return this.scheduleForm.timezone === viewerZone || typeof line.next !== 'number'
                ? ''
                : `${timeFormat(viewerZone).format(line.next)} your time`;
        },

        scheduleRuleSummary(trigger) {
            return ruleSummary(trigger);
        },

        scheduleCommandSummary(trigger) {
            return commandTypes[trigger.command.type].summary(trigger.command);
        },

        scheduleTriggerInvalid(index) {
            return this.blocksInvalid(triggerBlocks(this.scheduleForm.triggers[index], index));
        },

        toggleScheduleTrigger(index) {
            this.scheduleOpenTrigger = this.scheduleOpenTrigger === index ? null : index;
        },

        addScheduleTrigger(trigger = blankTrigger(this.scheduleForm.timezone)) {
            this.scheduleForm.triggers.push(trigger);
            this.scheduleOpenTrigger = this.scheduleForm.triggers.length - 1;
        },

        copyScheduleTrigger(index) {
            this.addScheduleTrigger(JSON.parse(JSON.stringify(this.scheduleForm.triggers[index])));
        },

        removeScheduleTrigger(index) {
            this.scheduleForm.triggers.splice(index, 1);
            this.scheduleOpenTrigger = null;
        },

        scheduleHasDay(trigger, code) {
            return trigger.parts.BYDAY.split(',').includes(code);
        },

        toggleScheduleDay(trigger, code) {
            const days = trigger.parts.BYDAY.split(',').filter((day) => day !== '');
            const order = (day) => weekdays.findIndex((weekday) => day.endsWith(weekday.code));
            trigger.parts.BYDAY = (days.includes(code) ? days.filter((day) => day !== code) : [...days, code])
                .sort((a, b) => order(a) - order(b))
                .join(',');
        },
    };
}
