import { apiRequest, bodyOrStatus } from './api.js';
import { describeLog } from './logs.js';
import { formatTime } from './tracks.js';

const PAGE_SIZE = 500;
const POLL_MS = 3000;
const WAIT_FOR_HISTORY_MS = 200;

const labels = {
    dj: (content) => content.details.filename?.split('/').at(-1),
    members: (content) => content.nickname ?? content.username,
};

const plain = (label) => (value) => ({ label, value: String(value) });

// In display order. A field returning null is hidden.
const djFields = {
    filename: plain('Track'),
    message: plain('Message'),
    encoding: plain('Encoding'),
    target_loops: plain('Loops'),
    duration_secs: (seconds) => ({
        label: 'Duration',
        value: seconds < 60 ? `${Number(seconds.toFixed(1))}s` : formatTime(seconds),
    }),
    playlist: (name, { playlist_played: played, playlist_total: total }) => ({
        label: 'Playlist',
        value: total ? `${name} (${played}/${total})` : name,
    }),
    playlist_played: () => null,
    playlist_total: () => null,
    signal_preset: plain('Signal preset'),
    channel_status: (status) => ({ label: 'Channel status', value: status || 'Cleared' }),
    announcement: plain('Announcement'),
    requested: (requested) => (requested ? { label: 'Requested', value: 'Yes' } : null),
    schedule: plain('Schedule'),
    rrule: plain('Rule'),
    command: plain('Command'),
    error: plain('Error'),
};
const memberFields = {
    username: plain('Username'),
    nickname: plain('Nickname'),
    user_id: plain('User ID'),
    channel_id: (channelId) => ({ label: 'Channel', value: channelId, channelId }),
};

// Every property that has a value, including ones missing from `known`.
function listFields(known, properties) {
    return Object.keys({ ...known, ...properties })
        .filter((key) => properties[key] !== null && properties[key] !== undefined)
        .map((key) => (known[key] ?? plain(key.replaceAll('_', ' ')))(properties[key], properties))
        .filter(Boolean);
}

export function toMarker(logType, { content }) {
    const { icon, title } = describeLog(logType, content);
    const { timestamp, action, ...member } = content;
    return {
        icon,
        title,
        time: Date.parse(timestamp),
        label: labels[logType](content) ?? title,
        fields: logType === 'dj' ? listFields(djFields, content.details) : listFields(memberFields, member),
    };
}

// The log stores Discord IDs as numbers too large for JavaScript to hold exactly, so this reads
// them as strings.
export function parsePage(text) {
    return JSON.parse(text.replace(/"((?:user|channel)_id)":\s*(\d+)/g, '"$1":"$2"'));
}

// Splits markers in time order into groups that each start at least `spacing` ms after the
// previous group's first marker.
export function groupMarkers(markers, spacing) {
    const groups = [];
    for (const marker of markers) {
        const group = groups.at(-1);
        if (group && marker.time - group[0].time < spacing) {
            group.push(marker);
        } else {
            groups.push([marker]);
        }
    }
    return groups;
}

// Shows a log on the timeline, back to the start of the waveform, and polls for new entries.
// Calls onError with a message when a request fails, and with an empty string once one succeeds.
// Returns a function that stops it.
export function followLog(guildId, logType, timeline, onError) {
    let markers = [];
    let loaded = false;
    let end = 0;
    let timer;
    let stopped = false;

    const readPage = async (params) => {
        const query = new URLSearchParams({ limit: PAGE_SIZE, ...params });
        const response = await apiRequest(`/api/guilds/${guildId}/logs/${logType}?${query}`, {
            errorMessage: bodyOrStatus,
        });
        const page = parsePage(await response.text());
        return { ...page, markers: page.entries.map((entry) => toMarker(logType, entry)) };
    };

    const loadBackTo = async (oldest) => {
        let page = await readPage({ direction: 'backward' });
        end = page.end_offset;
        let found = page.markers;
        while (!stopped && page.has_previous && page.markers.length > 0 && page.markers[0].time > oldest) {
            page = await readPage({ direction: 'backward', offset: page.start_offset });
            found = [...page.markers, ...found];
        }
        markers = found;
        loaded = true;
    };

    const poll = async () => {
        const oldest = timeline.oldest();
        if (oldest === null) {
            timer = setTimeout(poll, WAIT_FOR_HISTORY_MS);
            return;
        }
        try {
            if (loaded) {
                const page = await readPage({ direction: 'forward', offset: end });
                end = page.end_offset;
                markers = [...markers, ...page.markers];
            } else {
                await loadBackTo(oldest);
            }
            if (!stopped) {
                timeline.setMarkers(logType, markers);
                onError('');
            }
        } catch (e) {
            console.error('Error loading logs for the waveform:', e);
            if (!stopped) {
                onError(e.message);
            }
        }
        if (!stopped) {
            timer = setTimeout(poll, POLL_MS);
        }
    };
    poll();

    return () => {
        stopped = true;
        clearTimeout(timer);
    };
}
