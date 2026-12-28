(() => {
    const realFetch = window.fetch.bind(window);
    const fixtureBase = '/preview/fixtures';
    const registries = {
        'signal-presets': [
            'clear_signal',
            'strong_signal',
            'fading_signal',
            'weak_signal',
            'noise_pink',
            'noise_brown',
            'noise_white',
        ],
        playlists: ['noise', 'tts', 'track'],
        'dj-configs': ['default', 'quiet'],
        'tts-encodings': ['morse'],
        schedules: ['weekday', 'weekend'],
        games: ['combination-lock', 'escape-room', 'hidden-message', 'letter-board', 'passphrase-lock', 'three-strikes', 'timed-hints', 'word-hunt'],
        dialogues: ['gatekeeper'],
    };
    const defaultEntries = {
        'signal-presets': new Set(registries['signal-presets']),
        'tts-encodings': new Set(registries['tts-encodings']),
        games: new Set(['hidden-message']),
        dialogues: new Set(),
    };
    const modes = ['track', 'tts', 'noise'];
    const scheduleNames = ['weekday', 'weekend'];

    const store = {
        snapshots: {},
        registries: {},
        files: new Map(),
        folders: new Set(),
        botProfiles: {},
        logs: {},
        radio: null,
        active: new Set(),
        voice: new Map(),
        tracks: new Map(),
        live: new Map(),
        games: [],
    };

    const forcedMode = new URLSearchParams(window.location.search).get('dj');

    const loadJson = async (path) => (await realFetch(`${fixtureBase}/${path}`)).json();

    const ready = (async () => {
        const [guilds, channels, voiceChannels, roles, emojis, botProfile, trackListing, imageListing, memberLogs, djLogs, ...snapshots] =
            await Promise.all([
                loadJson('guilds.json'),
                loadJson('channels.json'),
                loadJson('voice-channels.json'),
                loadJson('roles.json'),
                loadJson('emojis.json'),
                loadJson('bot-profile.json'),
                loadJson('files/tracks.json'),
                loadJson('files/images.json'),
                loadJson('logs/members.json'),
                loadJson('logs/dj.json'),
                ...modes.map((mode) => loadJson(`snapshots/playing-${mode}.json`)),
            ]);
        store.guilds = guilds;
        store.channels = channels;
        store.voiceChannels = voiceChannels;
        Object.assign(store, { roles, emojis });
        const recent = (lines, spacing) =>
            lines.slice(-12).map((line, index) => ({
                ...line,
                timestamp: new Date(Date.now() - (11 - index) * spacing - 4000).toISOString(),
            }));
        store.logs = {
            members: [...memberLogs, ...recent(memberLogs, 17000)],
            dj: [...djLogs, ...recent(djLogs, 45000)],
        };
        setInterval(() => {
            store.logs.dj.push({ ...djLogs[store.logs.dj.length % djLogs.length], timestamp: new Date().toISOString() });
        }, 10000);
        for (const guild of guilds.guilds) {
            store.botProfiles[guild.guild_id] = { ...botProfile };
        }
        for (const file of [...trackListing.files, ...imageListing.files]) {
            store.files.set(file.key, file);
        }
        for (const folder of [...trackListing.folders, ...imageListing.folders]) {
            store.folders.add(folder);
        }
        modes.forEach((mode, index) => {
            store.snapshots[mode] = snapshots[index];
        });
        for (const [kind, names] of Object.entries(registries)) {
            const items = await Promise.all(names.map((name) => loadJson(`${kind}/${name}.json`)));
            store.registries[kind] = Object.fromEntries(items.map((item) => [item.name, item]));
        }
        const live = store.snapshots.track.guilds[0];
        store.active.add(live.guild_id);
        store.voice.set(live.guild_id, 'Lounge');
        store.radio = {
            mode: modes.includes(forcedMode) ? forcedMode : 'track',
            startedAt: Date.now(),
            text: null,
            preset: null,
            channelStatus: null,
            djConfig: live.dj_config,
            schedule: live.schedule,
            autoChannel: live.auto_channel,
            scheduleEvents: structuredClone(live.schedule_events),
            announcements: structuredClone(live.announcement_channels),
            activity: structuredClone(store.snapshots.track.current_activity),
        };
    })();

    const nextMode = (mode) => modes[(modes.indexOf(mode) + 1) % modes.length];

    const setMode = (mode) => {
        store.radio.mode = mode;
        store.radio.startedAt = Date.now();
        store.radio.text = null;
    };

    const durationOf = (guild) => Number.parseFloat(/\/ ([\d.]+)s\)/.exec(guild.dj_state.details)?.[1] ?? '0');

    const epochTime = (ms) => ({ secs_since_epoch: Math.floor(ms / 1000), nanos_since_epoch: (ms % 1000) * 1e6 });

    const trackEnded = (track) => {
        if (track.loops || !track.duration) {
            return false;
        }
        const startedAt = track.start_time.secs_since_epoch * 1000 + track.start_time.nanos_since_epoch / 1e6;
        return Date.now() - startedAt >= (track.duration.secs + track.duration.nanos / 1e9) * 1000;
    };

    const guildTracks = (guildId) => {
        if (!store.tracks.has(guildId)) {
            const now = epochTime(Date.now());
            const tracks = store.snapshots.track.guilds[0].tracks.map((track) => [
                track.name,
                { ...structuredClone(track), start_time: now },
            ]);
            store.tracks.set(guildId, new Map(tracks));
        }
        const tracks = store.tracks.get(guildId);
        for (const [name, track] of tracks) {
            if (trackEnded(track)) {
                tracks.delete(name);
            }
        }
        return tracks;
    };

    const trackDuration = (filename) =>
        structuredClone(
            store.snapshots.track.guilds[0].tracks.find((track) => track.filename === filename)?.duration ?? null,
        );

    const changeTrackState = ({ body }, guildId) => {
        const tracks = guildTracks(guildId);
        const track = tracks.get(body.name);
        if (body.state === 'start') {
            if (!body.filename) {
                return fail(400, 'Starting a track needs a filename');
            }
            tracks.set(body.name, {
                name: body.name,
                filename: body.filename,
                volume: body.volume ?? 1,
                loops: body.loops ?? true,
                start_time: epochTime(Date.now()),
                duration: trackDuration(body.filename),
            });
            return new Response(null, { status: 200 });
        }
        if (!track) {
            return body.state === 'stop'
                ? fail(500, `Failed to stop track: Track '${body.name}' not found`)
                : fail(404, `Track '${body.name}' not found. Use state=start to create a new track.`);
        }
        if (body.state === 'stop') {
            tracks.delete(body.name);
        } else {
            track.volume = body.volume ?? track.volume;
            track.loops = body.loops ?? track.loops;
        }
        return new Response(null, { status: 200 });
    };

    const namedResults = ({ game }) =>
        Object.fromEntries(
            (game?.named ?? []).map(({ name }) => [
                name,
                {
                    wait: { value: 10 - (Date.now() / 1000) % 10 },
                    'next step': { value: 'red' },
                    solved: { value: false },
                    'hints left': { value: 3 },
                    board: { value: '□□□□ □□ □□□ □□□ □□□□' },
                    length: { value: 20 },
                    'latest hint': { problem: 'the list has no item 0' },
                }[name] ?? { problem: "'message text' needs a player's message" },
            ]),
        );

    const buildSnapshot = () => {
        const { radio } = store;
        const modeTotal = durationOf(store.snapshots[radio.mode].guilds[0]);
        if (modeTotal > 0 && (Date.now() - radio.startedAt) / 1000 >= modeTotal) {
            setMode(forcedMode ? radio.mode : nextMode(radio.mode));
        }
        const snapshot = structuredClone(store.snapshots[radio.mode]);
        snapshot.type = 'snapshot';
        snapshot.current_activity = radio.activity;
        snapshot.messagers = store.games.map((game) => ({
            guild_id: game.guild_id,
            channel_id: game.channel_id,
            channel_name: store.channels.channels.find((channel) => channel.channel_id === game.channel_id)?.name,
            name: game.name,
            active: game.active,
            state: { ...game.state, named_results: namedResults(game.state) },
        }));
        const template = snapshot.guilds[0];
        snapshot.guilds = store.guilds.guilds
            .filter((entry) => store.active.has(entry.guild_id))
            .map((entry) => ({
                ...structuredClone(template),
                guild_id: entry.guild_id,
                name: entry.name,
                in_voice: store.voice.has(entry.guild_id),
                voice_channel_name: store.voice.get(entry.guild_id) ?? null,
            }));
        for (const guild of snapshot.guilds) {
            decorate(guild);
        }
        return snapshot;
    };

    const decorate = (guild) => {
        const { radio } = store;
        const elapsed = Math.max(0, (Date.now() - radio.startedAt) / 1000);
        const total = durationOf(guild);
        guild.tracks = structuredClone([...guildTracks(guild.guild_id).values()]).sort((a, b) =>
            a.name.localeCompare(b.name),
        );
        const timing = `(${Math.min(elapsed, total).toFixed(1)}s / ${total.toFixed(1)}s)`;
        const label = radio.text && radio.mode === 'tts' ? radio.text : guild.dj_state.details.replace(/ \(.*$/, '');
        guild.dj_state.details = `${label} ${timing}`;
        if (radio.preset) {
            guild.signal_preset = {
                ...guild.signal_preset,
                name: radio.preset,
                transitioning: false,
                parameters: structuredClone(store.registries['signal-presets'][radio.preset]),
            };
        }
        const live = store.live.get(guild.guild_id);
        if (live) {
            guild.signal_preset = {
                ...guild.signal_preset,
                name: live.name,
                source: 'override',
                remaining_seconds: null,
                edited: true,
                parameters: structuredClone(live),
            };
        }
        if (radio.channelStatus !== null) {
            guild.channel_status = { ...guild.channel_status, status: radio.channelStatus };
        }
        guild.announcement_channels = radio.announcements;
        guild.dj_config = radio.djConfig;
        guild.schedule = radio.schedule;
        guild.auto_channel = radio.autoChannel;
        guild.schedule_events = radio.schedule === 'weekday' ? radio.scheduleEvents : [];
    };

    const blankValue = (type) => {
        if (typeof type === 'object') {
            return type.choice ? type.choice[0] : [];
        }
        return { text: '', number: 0, duration: 0, yes_no: false }[type] ?? null;
    };

    const startingValues = (declared, field, given = {}) =>
        Object.fromEntries(
            declared.map((item) => [item.name, given[item.name] ?? item[field] ?? blankValue(item.type)]),
        );

    const folderOf = (key) => key.slice(0, key.lastIndexOf('/') + 1);

    const listFiles = (prefix) => {
        const folders = new Set();
        const files = [];
        for (const key of store.files.keys()) {
            if (key.startsWith(prefix)) {
                const rest = key.slice(prefix.length);
                const slash = rest.indexOf('/');
                if (slash === -1) {
                    files.push(store.files.get(key));
                } else {
                    folders.add(prefix + rest.slice(0, slash + 1));
                }
            }
        }
        for (const folder of store.folders) {
            const rest = folder.slice(prefix.length);
            if (folder.startsWith(prefix) && rest) {
                folders.add(prefix + rest.slice(0, rest.indexOf('/') + 1));
            }
        }
        return { prefix, folders: [...folders].sort(), files };
    };

    const addFile = (key, size) => {
        store.files.set(key, { key, size, last_modified: new Date().toISOString() });
        store.folders.add(folderOf(key));
    };

    const respond = (data, status = 200) =>
        new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
    const fail = (status, message) => new Response(message, { status });

    const bindMessager = (guildId, { channel_id, name, active }, state) => {
        if (store.games.some((entry) => entry.channel_id === channel_id && entry.name === name)) {
            return fail(409, `A game named "${name}" already exists in channel ${channel_id}`);
        }
        store.games.push({ guild_id: guildId, channel_id, name, active, state });
        return ok();
    };

    const conversationsIn = (mode, { steps }) =>
        mode === 'shared'
            ? [{ player: null, step: steps[0].name, turn: 1 }]
            : [
                  { player: '214906642741854210', step: steps[0].name, turn: 2 },
                  { player: '80351110224678912', step: steps.at(-1).name, turn: null },
              ];

    const updateRunningGames = (definition) => {
        const kept = (declared, old, values) => {
            const typeOf = (list, name) => JSON.stringify(list.find((item) => item.name === name)?.type);
            return Object.fromEntries(
                Object.entries(values).filter(([name]) => typeOf(declared, name) === typeOf(old, name)),
            );
        };
        for (const { state } of store.games.filter(({ state }) => state.game?.name === definition.name)) {
            const { settings, vars } = definition;
            state.settings = startingValues(settings, 'default', kept(settings, state.game.settings, state.settings));
            state.vars = startingValues(vars, 'initial', kept(vars, state.game.vars, state.vars));
            state.game = structuredClone(definition);
        }
    };

    const registryRoutes = Object.keys(registries).flatMap((kind) => [
        [
            'GET',
            new RegExp(`^/api/${kind}$`),
            () => {
                const names = Object.keys(store.registries[kind]);
                return respond(
                    defaultEntries[kind] ? names.map((name) => ({ name, default: defaultEntries[kind].has(name) })) : names,
                );
            },
        ],
        [
            'GET',
            new RegExp(`^/api/${kind}/([^/]+)$`),
            ([, name]) => {
                const item = store.registries[kind][decodeURIComponent(name)];
                return item ? respond(item) : fail(404, 'Not found');
            },
        ],
        [
            'PUT',
            new RegExp(`^/api/${kind}/([^/]+)$`),
            ([, name], { body }) => {
                const key = decodeURIComponent(name);
                if (defaultEntries[kind]?.has(key)) {
                    return fail(409, 'default entries cannot be overwritten; use Save as');
                }
                store.registries[kind][key] = { ...body, name: key };
                if (kind === 'games') {
                    updateRunningGames(store.registries.games[key]);
                }
                return respond(store.registries[kind][key]);
            },
        ],
        [
            'POST',
            new RegExp(`^/api/${kind}/([^/]+)$`),
            ([, name], { body }) => {
                const key = decodeURIComponent(name);
                if (key in store.registries[kind]) {
                    return fail(409, `A ${kind} named "${key}" already exists`);
                }
                store.registries[kind][key] = { ...body, name: key };
                return respond(store.registries[kind][key]);
            },
        ],
    ]);

    const guildRoute = (method, suffix, handler) => [
        method,
        new RegExp(`^/api/guilds/([^/]+)/${suffix}$`),
        ([, guildId, ...rest], request) => handler(request, guildId, rest),
    ];

    const ok = () => respond({ ok: true });

    const routes = [
        ['GET', /^\/api\/guilds$/, () => respond(store.guilds)],
        [
            'POST',
            /^\/api\/schedule-runs$/,
            (_match, { body }) =>
                respond(body.map((_rule, index) => new Date(Date.now() + (index + 1) * 3600 * 1000).toISOString())),
        ],
        guildRoute('GET', 'channels', () => respond(store.channels)),
        guildRoute('POST', 'channels/([^/]+)/send', ok),
        guildRoute('GET', 'roles', () => respond(store.roles)),
        guildRoute('GET', 'emojis', () => respond(store.emojis)),
        guildRoute('GET', 'voice-channels', () => respond(store.voiceChannels)),
        guildRoute('POST', 'voice-channels/([^/]+)/join', (_request, guildId, [channelId]) => {
            const channel = store.voiceChannels.channels.find((candidate) => candidate.channel_id === channelId);
            store.voice.set(guildId, channel?.name ?? null);
            return ok();
        }),
        guildRoute('POST', 'voice-channels/leave', (_request, guildId) => {
            store.voice.delete(guildId);
            return ok();
        }),
        guildRoute('GET', 'bot-profile', (_request, guildId) => respond(store.botProfiles[guildId] ?? {})),
        guildRoute('PUT', 'bot-profile', ({ body }, guildId) => {
            const current = store.botProfiles[guildId] ?? {};
            store.botProfiles[guildId] = {
                nick: 'nick' in body ? body.nick || null : current.nick,
                avatar_url: 'avatar' in body ? body.avatar || null : current.avatar_url,
                banner_url: 'banner' in body ? body.banner || null : current.banner_url,
            };
            return respond(store.botProfiles[guildId]);
        }),
        guildRoute('GET', 'logs/(members|dj)', (request, _guildId, [logType]) => {
            const lines = store.logs[logType];
            const limit = Number(request.query.get('limit'));
            const offset = request.query.get('offset');
            let start;
            let end;
            if (request.query.get('direction') === 'forward') {
                start = Number(offset);
                end = Math.min(lines.length, start + limit);
            } else {
                end = offset === null ? lines.length : Number(offset);
                start = Math.max(0, end - limit);
            }
            return respond({
                entries: lines.slice(start, end).map((content, index) => ({
                    content,
                    start_offset: start + index,
                    end_offset: start + index + 1,
                })),
                start_offset: start,
                end_offset: end,
                file_size: lines.length,
                has_previous: start > 0,
                has_next: end < lines.length,
            });
        }),
        guildRoute('POST', 'load', (_request, guildId) => {
            if (store.active.has(guildId)) {
                return fail(409, `Guild ${guildId} is already active`);
            }
            store.active.add(guildId);
            return ok();
        }),
        guildRoute('POST', 'unload', (_request, guildId) => {
            store.active.delete(guildId);
            store.voice.delete(guildId);
            return ok();
        }),
        guildRoute('POST', 'dj/advance',({ body }) => {
            setMode(modes.includes(body.playlist) ? body.playlist : nextMode(store.radio.mode));
            return ok();
        }),
        guildRoute('POST', 'dj/idle', ({ body }) => {
            if (body.signal_preset && !(body.signal_preset in store.registries['signal-presets'])) {
                return fail(404, `signal preset "${body.signal_preset}" not found`);
            }
            setMode('noise');
            return ok();
        }),
        guildRoute('POST', 'tts/play', ({ body }) => {
            setMode('tts');
            store.radio.text = body.message;
            return ok();
        }),
        guildRoute('POST', 'dj/channel-status', ({ body }) => {
            const status = body.status?.fixed ?? (typeof body.status === 'string' ? body.status : null);
            store.radio.channelStatus = status;
            return ok();
        }),
        guildRoute('POST', 'dj/config', ({ body }) => {
            if (!(body.config in store.registries['dj-configs'])) {
                return fail(400, `no DJ config "${body.config}"`);
            }
            store.radio.djConfig = body.config;
            return ok();
        }),
        ['GET', /^\/api\/schedules$/, () => respond(scheduleNames)],
        guildRoute('POST', 'dj/schedule', ({ body }) => {
            if (body.schedule && !scheduleNames.includes(body.schedule)) {
                return fail(400, `no schedule "${body.schedule}"`);
            }
            store.radio.schedule = body.schedule ?? '';
            return ok();
        }),
        guildRoute('POST', 'voice-channels/auto', ({ body }) => {
            store.radio.autoChannel = body.channel_id ?? '';
            return ok();
        }),
        guildRoute('POST', 'dj/signal-preset', ({ body }, guildId) => {
            store.live.delete(guildId);
            if (body.tier !== 'override' || body.preset) {
                store.radio.preset = body.preset ?? null;
            }
            return ok();
        }),
        guildRoute('POST', 'dj/announcement-channels', ({ body }) => {
            const channel = store.channels.channels.find((candidate) => candidate.channel_id === body.channel_id);
            if (channel && !store.radio.announcements.some((entry) => entry.channel_id === channel.channel_id)) {
                store.radio.announcements.push(channel);
            }
            return ok();
        }),
        guildRoute('DELETE', 'dj/announcement-channels/([^/]+)', (_request, _guildId, [channelId]) => {
            store.radio.announcements = store.radio.announcements.filter((entry) => entry.channel_id !== channelId);
            return ok();
        }),
        guildRoute('POST', 'messagers', ({ body }, guildId) =>
            bindMessager(guildId, body, { ...body.handler, last_guess: null, guessed: [] }),
        ),
        guildRoute('POST', 'messagers/rules-game', ({ body }, guildId) => {
            const definition = store.registries.games[body.game];
            if (!definition) {
                return fail(422, `game "${body.game}" (games/${body.game}.json) is missing or invalid`);
            }
            return bindMessager(guildId, body, {
                type: 'Game',
                game: structuredClone(definition),
                settings: startingValues(definition.settings, 'default', body.settings),
                vars: startingValues(definition.vars, 'initial'),
                ...(body.game === 'letter-board' && {
                    latest_error: {
                        problem:
                            "player's message, rule 1: a number is divided by zero (line 4, position 37)",
                        message: 'e',
                    },
                }),
            });
        }),
        guildRoute('POST', 'messagers/dialogue', ({ body }, guildId) => {
            const definition = store.registries.dialogues[body.dialogue];
            if (!definition) {
                return fail(422, `dialogue "${body.dialogue}" (dialogues/${body.dialogue}.json) is missing or invalid`);
            }
            const shared = definition.vars.filter((item) => item.shared);
            return bindMessager(guildId, body, {
                type: 'Dialogue',
                definition: structuredClone(definition),
                mode: body.mode,
                settings: startingValues(definition.settings, 'default', body.settings),
                shared_vars: startingValues(shared, 'initial'),
                conversations: conversationsIn(body.mode, definition),
                ...(body.dialogue === 'gatekeeper' && {
                    latest_error: { problem: "step 'riddle': the text is empty", message: 'swordfish' },
                }),
            });
        }),
        guildRoute('PATCH', 'messagers/([^/]+)/([^/]+)', ({ body }, _guildId, [channelId, name]) => {
            const game = store.games.find(
                (entry) => entry.channel_id === channelId && entry.name === decodeURIComponent(name),
            );
            game.active = body.active ?? game.active;
            if (body.config && game.state.type === 'Game') {
                game.state.settings = startingValues(game.state.game.settings, 'default', body.config);
            } else if (body.config && game.state.type === 'Dialogue') {
                const { definition, mode } = game.state;
                game.state.settings = startingValues(definition.settings, 'default', body.config.settings);
                if (body.config.mode !== mode) {
                    game.state.mode = body.config.mode;
                    game.state.conversations = body.config.mode === 'shared' ? conversationsIn('shared', definition) : [];
                }
            } else if (body.config) {
                game.state.config = body.config;
            }
            return ok();
        }),
        guildRoute('DELETE', 'messagers/([^/]+)/([^/]+)', (_request, _guildId, [channelId, name]) => {
            store.games = store.games.filter(
                (entry) => entry.channel_id !== channelId || entry.name !== decodeURIComponent(name),
            );
            return ok();
        }),
        guildRoute('POST', 'track/play', ok),
        guildRoute('POST', 'tracks', changeTrackState),
        [
            'POST',
            /^\/api\/activity\/set$/,
            (_match, { body }) => {
                store.radio.activity = { activity_type: body.activity_type, status: body.status };
                return ok();
            },
        ],
        ['GET', /^\/api\/files$/, (_match, { query }) => respond(listFiles(query.get('prefix') ?? ''))],
        [
            'DELETE',
            /^\/api\/files$/,
            (_match, { query }) => {
                const key = query.get('key') ?? '';
                const references = Object.values(store.registries.playlists)
                    .filter((playlist) => playlist.entries.some((entry) => entry.filename === `s3://${key}`))
                    .map((playlist) => `playlist "${playlist.name}"`);
                if (references.length > 0) {
                    return fail(409, `${key} is still used by: ${references.join(', ')}`);
                }
                if (!store.files.delete(key)) {
                    return fail(404, 'object not found');
                }
                return new Response(null, { status: 204 });
            },
        ],
        [
            'POST',
            /^\/api\/tts-validate$/,
            (_match, { body }) => {
                const requested = body.folder ?? `tts/${body.name}/`;
                const folder = requested.endsWith('/') ? requested : `${requested}/`;
                if (folder === 'audio/complete/') {
                    return respond({ folder, missing_files: [], invalid_files: [] });
                }
                return respond({ folder, missing_files: Object.values(body.character_set).slice(-1), invalid_files: [] });
            },
        ],
        [
            'DELETE',
            /^\/api\/files\/folders$/,
            (_match, { query }) => {
                const prefix = query.get('prefix') ?? '';
                if (!/^(tracks|tts|images)\/[^/]+(\/[^/]+)*\/$/.test(prefix)) {
                    return fail(400, `Invalid prefix "${prefix}"; it must be a folder under tracks/, tts/ or images/`);
                }
                const hasFile = [...store.files.keys()].some((key) => key.startsWith(prefix));
                const hasSubfolder = [...store.folders].some((folder) => folder !== prefix && folder.startsWith(prefix));
                if (hasFile || hasSubfolder) {
                    return fail(409, 'folder is not empty');
                }
                store.folders.delete(prefix);
                return new Response(null, { status: 204 });
            },
        ],
        [
            'POST',
            /^\/api\/files\/folders$/,
            (_match, { body }) => {
                if (!/^[A-Za-z0-9_-]+$/.test(body.name)) {
                    return fail(400, 'Folder names may contain only letters, digits, - and _');
                }
                store.folders.add(`${body.prefix}${body.name}/`);
                return ok();
            },
        ],
        ...registryRoutes,
    ];

    window.fetch = async (input, init = {}) => {
        const url = new URL(typeof input === 'string' ? input : input.url, window.location.origin);
        if (!url.pathname.startsWith('/api/')) {
            return realFetch(input, init);
        }
        await ready;
        const method = (init.method ?? 'GET').toUpperCase();
        const body = typeof init.body === 'string' ? JSON.parse(init.body) : undefined;
        for (const [routeMethod, pattern, handler] of routes) {
            const match = routeMethod === method ? pattern.exec(url.pathname) : null;
            if (match) {
                return handler(match, { body, query: url.searchParams });
            }
        }
        return fail(404, 'Not mocked in preview');
    };

    const analysisBands = 32;

    const analysisHello = {
        type: 'hello',
        sample_rate: 48000,
        frame_ms: 20,
        bands: analysisBands,
        band_edges_hz: Array.from({ length: analysisBands + 1 }, (_, i) => 20 * 1000 ** (i / analysisBands)),
        db_floor: -80,
        offsets: { rms: 0, bands: 1 },
    };

    const analysisLevel = (db) =>
        Math.round(Math.min(Math.max(1 - db / analysisHello.db_floor, 0), 1) * 255);

    class MockAnalysisSocket {
        constructor() {
            this.readyState = 0;
            this.binaryType = 'blob';
            this.onopen = null;
            this.onmessage = null;
            this.onclose = null;
            this.onerror = null;
            this.tick = 0;
            ready.then(() => {
                this.readyState = 1;
                this.onopen?.({});
                this.onmessage?.({ data: JSON.stringify(analysisHello) });
                this.timer = setInterval(() => this.sendFrame(), 20);
            });
        }

        sendFrame() {
            this.tick += 1;
            const time = this.tick * 0.02;
            const kick = Math.exp(-(time % 0.5) * 10);
            const hat = Math.exp(-((time + 0.25) % 0.5) * 25);
            const { offsets } = analysisHello;
            const frame = new Uint8Array(offsets.bands + analysisBands);
            frame[offsets.rms] = analysisLevel(-16 + kick * 6 + Math.random() * 2);
            for (let band = 0; band < analysisBands; band++) {
                const position = band / (analysisBands - 1);
                const db =
                    -32 -
                    position * 16 +
                    6 * Math.sin(time * 0.7 + band * 0.45) +
                    Math.random() * 6 +
                    (position < 0.25 ? 24 * kick * (1 - position / 0.25) : 0) +
                    (position > 0.7 ? 16 * hat : 0);
                frame[offsets.bands + band] = analysisLevel(db);
            }
            this.onmessage?.({ data: frame.buffer });
        }

        close() {
            clearInterval(this.timer);
            this.readyState = 3;
            this.onclose?.({});
        }
    }

    class MockWaveformSocket {
        constructor() {
            this.binaryType = 'blob';
            this.onmessage = null;
            this.onclose = null;
            this.index = 0;
            ready.then(() => {
                this.onmessage?.({ data: JSON.stringify({ type: 'hello', column_ms: 20, capacity: 180000 }) });
                // Ten minutes of history with a 40 second pause near its end.
                const now = Date.now();
                this.send(29000, now - 650000 + 10000);
                this.send(500, now - 10000);
                this.next = now;
                this.timer = setInterval(() => {
                    this.send(1, this.next);
                    this.next += 20;
                }, 20);
            });
        }

        send(columns, time) {
            const data = new ArrayBuffer(16 + columns * 4);
            const view = new DataView(data);
            view.setBigUint64(0, BigInt(this.index), true);
            view.setBigUint64(8, BigInt(time), true);
            const peaks = new Int8Array(data, 16);
            for (let column = 0; column < columns; column++, this.index++) {
                const seconds = this.index * 0.02;
                const loudness = 40 + 30 * Math.sin(seconds * 0.3) + 50 * Math.exp(-(seconds % 0.5) * 10);
                for (let channel = 0; channel < 2; channel++) {
                    const peak = loudness * (0.7 + Math.random() * 0.3);
                    peaks[column * 4 + channel * 2] = -peak;
                    peaks[column * 4 + channel * 2 + 1] = peak;
                }
            }
            this.onmessage?.({ data });
        }

        close() {
            clearInterval(this.timer);
            this.onclose?.({});
        }
    }

    class MockWebSocket extends EventTarget {
        constructor(url) {
            if (url.includes('/waveform')) {
                return new MockWaveformSocket();
            }
            if (url.includes('/analysis')) {
                return new MockAnalysisSocket();
            }
            super();
            this.readyState = 0;
            this.onopen = null;
            this.onmessage = null;
            this.onclose = null;
            this.onerror = null;
            ready.then(() => {
                this.readyState = 1;
                this.onopen?.({});
                this.sendSnapshot();
                this.timer = setInterval(() => this.sendSnapshot(), 1000);
            });
        }

        sendSnapshot() {
            this.onmessage?.({ data: JSON.stringify(buildSnapshot()) });
        }

        send(message) {
            const request = JSON.parse(message);
            const guild = buildSnapshot().guilds.find((candidate) => candidate.guild_id === request.guild_id);
            if (request.type === 'edit_live_signal' && guild?.signal_preset.parameters) {
                const parameters = structuredClone(guild.signal_preset.parameters);
                parameters.sources ??= {};
                parameters.effects ??= {};
                parameters.chain ??= [];
                for (const { op, name, chain, ...entry } of request.edits) {
                    if (op === 'set_source') {
                        parameters.sources[name] = entry;
                    } else if (op === 'delete_source') {
                        delete parameters.sources[name];
                    } else if (op === 'set_effect') {
                        parameters.effects[name] = entry;
                    } else if (op === 'delete_effect') {
                        delete parameters.effects[name];
                    } else {
                        parameters.chain = chain;
                    }
                }
                store.live.set(guild.guild_id, parameters);
            }
        }

        close() {
            clearInterval(this.timer);
            this.readyState = 3;
            this.onclose?.({});
        }
    }
    window.WebSocket = MockWebSocket;

    const failedUploads = new Set();

    class MockUploadRequest {
        constructor() {
            this.upload = { onprogress: null };
            this.onload = null;
            this.onerror = null;
            this.status = 0;
            this.responseText = '';
        }

        open(_method, url) {
            this.prefix = new URL(url, window.location.origin).searchParams.get('prefix') ?? '';
        }

        send(form) {
            const file = form.get('file');
            let loaded = 0;
            const timer = setInterval(() => {
                loaded = Math.min(loaded + 25, 100);
                this.upload.onprogress?.({ lengthComputable: true, loaded, total: 100 });
                if (loaded === 100) {
                    clearInterval(timer);
                    const key = `${this.prefix}${file.name}`;
                    if (file.name.startsWith('fail') && !failedUploads.has(key)) {
                        failedUploads.add(key);
                        this.status = 500;
                        this.responseText = 'Simulated upload failure';
                        this.onload?.({});
                        return;
                    }
                    addFile(key, file.size);
                    this.status = 200;
                    this.responseText = JSON.stringify({ key });
                    this.onload?.({});
                }
            }, 150);
        }
    }
    window.XMLHttpRequest = MockUploadRequest;
})();
