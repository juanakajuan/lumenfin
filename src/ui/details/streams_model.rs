use crate::{
    addon::{Addon, Stream, StreamSource},
    store::Entry,
};

pub(super) struct StreamPanelInput<'a, 'b> {
    pub sources: &'a [(usize, Stream)],
    pub addon_filter: Option<usize>,
    pub torbox_only: bool,
    pub limit: usize,
    pub meta_kind: &'b str,
    pub active_vid: &'b str,
    pub history: &'b [Entry],
    pub addons: &'b [Addon],
}

pub(super) struct StreamPanelModel<'a> {
    pub providers: Vec<usize>,
    pub total_addon_sources: usize,
    pub torbox_count: usize,
    pub filtered: Vec<(usize, usize, &'a Stream)>,
    pub shown_len: usize,
    pub group_order: Vec<usize>,
    pub last_used_idx: Option<usize>,
    pub top_direct: Option<(StreamSource, String)>,
}

impl<'a> StreamPanelModel<'a> {
    pub fn build(input: StreamPanelInput<'a, '_>) -> Self {
        let mut providers = Vec::new();
        let mut total_addon_sources = 0usize;
        let mut torbox_count = 0usize;
        let mut filtered = Vec::new();

        for (source_idx, (provider, stream)) in input.sources.iter().enumerate() {
            if !providers.contains(provider) {
                providers.push(*provider);
            }
            if input.addon_filter.is_none_or(|wanted| *provider == wanted) {
                total_addon_sources += 1;
                if stream.is_torbox() {
                    torbox_count += 1;
                }
                if !input.torbox_only || stream.is_torbox() {
                    filtered.push((source_idx, *provider, stream));
                }
            }
        }

        let shown_len = filtered.len().min(input.limit);
        let shown = &filtered[..shown_len];
        let shown_pairs: Vec<(usize, &Stream)> = shown.iter().map(|&(_, p, s)| (p, s)).collect();
        let last_used_idx = input
            .history
            .iter()
            .find(|e| {
                e.meta.kind == input.meta_kind
                    && e.video_id == input.active_vid
                    && e.last_stream.is_some()
            })
            .and_then(|e| e.last_stream.as_ref())
            .and_then(|saved| saved.find_match_index(&shown_pairs, input.addons));

        let top_direct = filtered
            .iter()
            .find(|(_, _, s)| !s.is_external())
            .map(|(_, _, s)| {
                let label = if !s.name.trim().is_empty() {
                    s.name.clone()
                } else if !s.label.trim().is_empty() {
                    s.label.clone()
                } else {
                    "Top stream".into()
                };
                (s.source.clone(), label)
            });

        let mut group_order = Vec::new();
        for &(_, provider, _) in shown {
            if !group_order.contains(&provider) {
                group_order.push(provider);
            }
        }

        Self {
            providers,
            total_addon_sources,
            torbox_count,
            filtered,
            shown_len,
            group_order,
            last_used_idx,
            top_direct,
        }
    }

    pub fn shown(&self) -> &[(usize, usize, &'a Stream)] {
        &self.filtered[..self.shown_len]
    }
}
