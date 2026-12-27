import { apiRequest, bodyOrStatus } from './api.js';
import { describeLog } from './logs.js';

const PAGE_SIZE = 500;
const POLL_MS = 3000;
const WAIT_FOR_HISTORY_MS = 200;

const labels = {
    dj: (content) => content.details.filename?.split('/').at(-1),
    members: (content) => content.nickname ?? content.username,
};

function toMarker(logType, { content }) {
    const described = describeLog(logType, content);
    return {
        ...described,
        time: Date.parse(content.timestamp),
        label: labels[logType](content) ?? described.title,
    };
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
        const page = await response.json();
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
