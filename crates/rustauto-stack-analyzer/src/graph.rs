use crate::{CallEdgeKind, FuncInfo, StackSizeSource};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Copy)]
pub(super) struct WorstMemo {
    pub(super) stack_bytes: u64,
    pub(super) upper_csa: u64,
    pub(super) lower_csa: u64,
    pub(super) best_callee: Option<usize>,
    pub(super) has_cycle: bool,
    pub(super) unresolved_indirect: bool,
    pub(super) has_unknown_frame: bool,
    pub(super) has_dynamic_stack: bool,
}

#[derive(Debug, Clone)]
pub(super) struct WorstResult {
    pub(super) stack_bytes: u64,
    pub(super) upper_csa: u64,
    pub(super) lower_csa: u64,
    pub(super) chain: Vec<String>,
    pub(super) has_cycle: bool,
    pub(super) unresolved_indirect: bool,
    pub(super) has_unknown_frame: bool,
    pub(super) has_dynamic_stack: bool,
}

impl WorstResult {
    pub(super) fn total_csa(&self) -> u64 {
        self.upper_csa + self.lower_csa
    }
}

pub(super) struct SccPartition {
    /// Maps each node ID `0..n` to its SCC index `0..sccs.len()`.
    pub(super) node_scc: Vec<usize>,
    /// Member node IDs for each SCC, in Tarjan reverse topological order (sinks first).
    pub(super) sccs: Vec<Vec<usize>>,
    /// Whether each SCC contains a cycle (`len > 1` or a self-loop).
    pub(super) is_cyclic: Vec<bool>,
    /// Sorted symbol names for each cyclic SCC (for `AnalysisReport::recursive_sccs`).
    pub(super) recursive_sccs: Vec<Vec<String>>,
}

pub(super) struct NodeAccum {
    pub(super) best_child_stack: u64,
    pub(super) best_child_stack_csa: u64,
    pub(super) best_child_upper_csa: u64,
    pub(super) best_child_lower_csa: u64,
    pub(super) best_callee: Option<usize>,
    pub(super) has_cycle: bool,
    pub(super) unresolved: bool,
    pub(super) has_unknown: bool,
    pub(super) has_dynamic: bool,
}

impl NodeAccum {
    pub(super) fn new(graph: &CallGraph<'_>, node_id: usize, is_tricore: bool) -> Self {
        let (best_child_upper_csa, best_child_lower_csa) = if is_tricore {
            let u = graph.unbound_indirect_csa[node_id];
            let e = graph.external_edge_csa[node_id];
            if e.0 + e.1 > u.0 + u.1 { e } else { u }
        } else {
            (0, 0)
        };
        Self {
            best_child_stack: 0,
            best_child_stack_csa: 0,
            best_child_upper_csa,
            best_child_lower_csa,
            best_callee: None,
            has_cycle: false,
            unresolved: graph.has_unresolved_indirect[node_id],
            has_unknown: graph.has_unknown_frame[node_id],
            has_dynamic: graph.has_dynamic_stack[node_id],
        }
    }

    fn apply_self_loop(&mut self, kind: CallEdgeKind, is_tricore: bool) {
        let (edge_upper, edge_lower) = if is_tricore {
            kind.tricore_csa_cost()
        } else {
            (0, 0)
        };
        self.has_cycle = true;
        if edge_upper + edge_lower > self.best_child_upper_csa + self.best_child_lower_csa {
            self.best_child_upper_csa = edge_upper;
            self.best_child_lower_csa = edge_lower;
        }
    }

    fn apply_child(
        &mut self,
        callee_id: usize,
        kind: CallEdgeKind,
        child: WorstMemo,
        is_tricore: bool,
        name: &str,
    ) -> Result<(), String> {
        let (edge_upper, edge_lower) = if is_tricore {
            kind.tricore_csa_cost()
        } else {
            (0, 0)
        };
        self.has_cycle |= child.has_cycle;
        self.unresolved |= child.unresolved_indirect;
        self.has_unknown |= child.has_unknown_frame;
        self.has_dynamic |= child.has_dynamic_stack;

        let path_upper = edge_upper
            .checked_add(child.upper_csa)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
        let path_lower = edge_lower
            .checked_add(child.lower_csa)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
        let path_csa = path_upper
            .checked_add(path_lower)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;

        if path_csa > self.best_child_upper_csa + self.best_child_lower_csa {
            self.best_child_upper_csa = path_upper;
            self.best_child_lower_csa = path_lower;
        }
        if child.stack_bytes > self.best_child_stack
            || (child.stack_bytes == self.best_child_stack && path_csa > self.best_child_stack_csa)
        {
            self.best_child_stack = child.stack_bytes;
            self.best_child_stack_csa = path_csa;
            self.best_callee = Some(callee_id);
        }
        Ok(())
    }

    fn finish(
        self,
        graph: &CallGraph<'_>,
        node_id: usize,
        is_tricore: bool,
    ) -> Result<WorstMemo, String> {
        let name = graph.names[node_id];
        let self_lower_csa = if is_tricore && graph.has_svlcx[node_id] {
            1u64
        } else {
            0u64
        };
        let total_stack = graph.frame_bytes[node_id]
            .checked_add(self.best_child_stack)
            .ok_or_else(|| format!("stack usage overflow while analyzing '{name}'"))?;
        let total_lower = self_lower_csa
            .checked_add(self.best_child_lower_csa)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
        self.best_child_upper_csa
            .checked_add(total_lower)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;

        Ok(WorstMemo {
            stack_bytes: total_stack,
            upper_csa: self.best_child_upper_csa,
            lower_csa: total_lower,
            best_callee: self.best_callee,
            has_cycle: self.has_cycle,
            unresolved_indirect: self.unresolved,
            has_unknown_frame: self.has_unknown,
            has_dynamic_stack: self.has_dynamic,
        })
    }
}

pub(super) struct CallGraph<'a> {
    pub(super) names: Vec<&'a str>,
    pub(super) name_to_id: HashMap<&'a str, usize>,
    pub(super) frame_bytes: Vec<u64>,
    pub(super) has_svlcx: Vec<bool>,
    pub(super) has_unresolved_indirect: Vec<bool>,
    pub(super) has_unknown_frame: Vec<bool>,
    pub(super) has_dynamic_stack: Vec<bool>,
    /// Max `(upper, lower)` TriCore CSA cost from unbound indirect call sites.
    pub(super) unbound_indirect_csa: Vec<(u64, u64)>,
    /// Max `(upper, lower)` TriCore CSA cost from resolved external call edges.
    pub(super) external_edge_csa: Vec<(u64, u64)>,
    /// Dense internal outgoing edges `(callee_id, kind)`.
    pub(super) adj: Vec<Vec<(usize, CallEdgeKind)>>,
}

impl<'a> CallGraph<'a> {
    pub(super) fn from_funcs(funcs: &'a BTreeMap<String, FuncInfo>) -> Self {
        let n = funcs.len();
        let mut names = Vec::with_capacity(n);
        let mut name_to_id = HashMap::with_capacity(n);
        let mut frame_bytes = Vec::with_capacity(n);
        let mut has_svlcx = Vec::with_capacity(n);
        let mut has_unresolved_indirect = Vec::with_capacity(n);
        let mut has_unknown_frame = Vec::with_capacity(n);
        let mut has_dynamic_stack = Vec::with_capacity(n);

        for (id, (name, info)) in funcs.iter().enumerate() {
            names.push(name.as_str());
            name_to_id.insert(name.as_str(), id);
            frame_bytes.push(info.frame_bytes);
            has_svlcx.push(info.has_svlcx);
            has_unresolved_indirect.push(info.has_unresolved_indirect());
            has_unknown_frame.push(info.stack_size_source == StackSizeSource::Unknown);
            has_dynamic_stack.push(info.stack_size_source == StackSizeSource::Dynamic);
        }

        let mut unbound_indirect_csa = vec![(0u64, 0u64); n];
        let mut external_edge_csa = vec![(0u64, 0u64); n];
        let mut adj = Vec::with_capacity(n);

        let bump_max = |slot: &mut (u64, u64), cand: (u64, u64)| {
            if cand.0 + cand.1 > slot.0 + slot.1 {
                *slot = cand;
            }
        };

        for (id, info) in funcs.values().enumerate() {
            let mut callees =
                Vec::with_capacity(info.direct_calls.len() + info.bound_indirect_callees.len());
            for edge in &info.direct_calls {
                if let Some(&callee_id) = name_to_id.get(edge.target.as_str()) {
                    callees.push((callee_id, edge.kind));
                } else {
                    bump_max(&mut external_edge_csa[id], edge.kind.tricore_csa_cost());
                }
            }
            if !info.indirect_call_sites.is_empty() {
                for site in &info.indirect_call_sites {
                    if site.bound_callees.is_empty() {
                        bump_max(&mut unbound_indirect_csa[id], site.kind.tricore_csa_cost());
                    } else {
                        for callee in &site.bound_callees {
                            if let Some(&callee_id) = name_to_id.get(callee.as_str()) {
                                callees.push((callee_id, site.kind));
                            } else {
                                bump_max(&mut external_edge_csa[id], site.kind.tricore_csa_cost());
                            }
                        }
                    }
                }
            } else if info.indirect_calls > 0 || !info.bound_indirect_callees.is_empty() {
                if info.bound_indirect_callees.is_empty() {
                    bump_max(&mut unbound_indirect_csa[id], (1, 0));
                } else {
                    for callee in &info.bound_indirect_callees {
                        if let Some(&callee_id) = name_to_id.get(callee.as_str()) {
                            callees.push((callee_id, CallEdgeKind::Call));
                        } else {
                            bump_max(&mut external_edge_csa[id], (1, 0));
                        }
                    }
                }
            }
            adj.push(callees);
        }

        Self {
            names,
            name_to_id,
            frame_bytes,
            has_svlcx,
            has_unresolved_indirect,
            has_unknown_frame,
            has_dynamic_stack,
            unbound_indirect_csa,
            external_edge_csa,
            adj,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.names.len()
    }

    #[cfg(test)]
    pub(super) fn compute_scc_partition(&self) -> SccPartition {
        self.compute_scc_partition_with_bounds(&BTreeMap::new()).0
    }

    fn is_scc_fully_bounded(&self, scc_ids: &[usize], bounds: &[Option<u32>]) -> bool {
        if !scc_ids.iter().any(|&id| bounds[id].is_some()) {
            return false;
        }
        let scc_set: BTreeSet<usize> = scc_ids.iter().copied().collect();
        let unbounded: Vec<usize> = scc_ids
            .iter()
            .copied()
            .filter(|&id| bounds[id].is_none())
            .collect();
        if unbounded.is_empty() {
            return true;
        }
        let mut in_deg: HashMap<usize, usize> = unbounded.iter().map(|&id| (id, 0usize)).collect();
        let mut sub_adj: HashMap<usize, Vec<usize>> = HashMap::new();
        for &u in &unbounded {
            for &(v, _) in &self.adj[u] {
                if scc_set.contains(&v) && bounds[v].is_none() {
                    if v == u {
                        return false;
                    }
                    sub_adj.entry(u).or_default().push(v);
                    if let Some(d) = in_deg.get_mut(&v) {
                        *d += 1;
                    }
                }
            }
        }
        let mut queue: Vec<usize> = in_deg
            .iter()
            .filter_map(|(&u, &d)| (d == 0).then_some(u))
            .collect();
        let mut visited = 0usize;
        while let Some(u) = queue.pop() {
            visited += 1;
            if let Some(neighbors) = sub_adj.get(&u) {
                for &v in neighbors {
                    if let Some(d) = in_deg.get_mut(&v) {
                        *d -= 1;
                        if *d == 0 {
                            queue.push(v);
                        }
                    }
                }
            }
        }
        visited == unbounded.len()
    }

    pub(super) fn compute_scc_partition_with_bounds(
        &self,
        recursion_bounds: &BTreeMap<String, u32>,
    ) -> (SccPartition, Vec<bool>) {
        let n = self.len();
        let mut bounds = vec![None; n];
        for (sym, &limit) in recursion_bounds {
            if let Some(&id) = self.name_to_id.get(sym.as_str()) {
                bounds[id] = Some(limit);
            }
        }
        let mut in_bounded_scc = vec![false; n];
        let mut index = 0usize;
        let mut indices = vec![None; n];
        let mut low = vec![0usize; n];
        let mut stack = Vec::new();
        let mut on_stack = vec![false; n];
        let mut node_scc = vec![0usize; n];
        let mut sccs = Vec::new();
        let mut is_cyclic = Vec::new();
        let mut recursive_sccs = Vec::new();
        let mut frames: Vec<(usize, usize)> = Vec::new();

        for start in 0..n {
            if indices[start].is_some() {
                continue;
            }
            indices[start] = Some(index);
            low[start] = index;
            index += 1;
            stack.push(start);
            on_stack[start] = true;
            frames.push((start, 0));

            while let Some(&mut (v, ref mut edge_idx)) = frames.last_mut() {
                if *edge_idx < self.adj[v].len() {
                    let (w, _) = self.adj[v][*edge_idx];
                    *edge_idx += 1;
                    if indices[w].is_none() {
                        indices[w] = Some(index);
                        low[w] = index;
                        index += 1;
                        stack.push(w);
                        on_stack[w] = true;
                        frames.push((w, 0));
                    } else if on_stack[w] {
                        let iw = indices[w].unwrap();
                        if iw < low[v] {
                            low[v] = iw;
                        }
                    }
                } else {
                    frames.pop();
                    if low[v] == indices[v].unwrap() {
                        let scc_id = sccs.len();
                        let mut scc_ids = Vec::new();
                        while let Some(w) = stack.pop() {
                            on_stack[w] = false;
                            node_scc[w] = scc_id;
                            scc_ids.push(w);
                            if w == v {
                                break;
                            }
                        }
                        let is_self_loop = scc_ids.len() == 1
                            && self.adj[scc_ids[0]].iter().any(|&(w, _)| w == scc_ids[0]);
                        let cyclic = scc_ids.len() > 1 || is_self_loop;
                        if cyclic {
                            scc_ids.sort_unstable();
                            if self.is_scc_fully_bounded(&scc_ids, &bounds) {
                                for &id in &scc_ids {
                                    in_bounded_scc[id] = true;
                                }
                            } else {
                                recursive_sccs.push(
                                    scc_ids
                                        .iter()
                                        .map(|&id| self.names[id].to_string())
                                        .collect(),
                                );
                            }
                        }
                        sccs.push(scc_ids);
                        is_cyclic.push(cyclic);
                    }
                    if let Some(&(parent, _)) = frames.last()
                        && low[v] < low[parent]
                    {
                        low[parent] = low[v];
                    }
                }
            }
        }
        (
            SccPartition {
                node_scc,
                sccs,
                is_cyclic,
                recursive_sccs,
            },
            in_bounded_scc,
        )
    }

    #[cfg(test)]
    pub(super) fn find_sccs(&self) -> Vec<Vec<String>> {
        self.compute_scc_partition().recursive_sccs
    }

    fn compute_scc_memo(
        &self,
        scc_id: usize,
        is_tricore: bool,
        partition: &SccPartition,
        memo: &mut [Option<WorstMemo>],
        scratch_rank: &mut Option<Vec<usize>>,
    ) -> Result<(), String> {
        const CYCLE_MEMO: WorstMemo = WorstMemo {
            stack_bytes: 0,
            upper_csa: 0,
            lower_csa: 0,
            best_callee: None,
            has_cycle: true,
            unresolved_indirect: false,
            has_unknown_frame: false,
            has_dynamic_stack: false,
        };

        let scc = &partition.sccs[scc_id];
        if !partition.is_cyclic[scc_id] {
            let u = scc[0];
            let mut acc = NodeAccum::new(self, u, is_tricore);
            for &(v, kind) in &self.adj[u] {
                let child = memo[v].unwrap();
                acc.apply_child(v, kind, child, is_tricore, self.names[u])?;
            }
            memo[u] = Some(acc.finish(self, u, is_tricore)?);
            return Ok(());
        }

        if scc.len() == 1 {
            let u = scc[0];
            let mut acc = NodeAccum::new(self, u, is_tricore);
            for &(v, kind) in &self.adj[u] {
                if v == u {
                    acc.apply_self_loop(kind, is_tricore);
                } else {
                    let child = memo[v].unwrap();
                    acc.apply_child(v, kind, child, is_tricore, self.names[u])?;
                }
            }
            let mut res = acc.finish(self, u, is_tricore)?;
            res.has_cycle = true;
            memo[u] = Some(res);
            return Ok(());
        }

        // Multi-node cyclic SCC: collapse intra-SCC traversal onto a single
        // O(|V_C| + |E_C|) acyclic pass and propagate diagnostic flags across
        // all member nodes and cross-SCC exits.
        let m = scc.len();
        let rank_buf = scratch_rank.get_or_insert_with(|| vec![usize::MAX; self.len()]);
        let mut scc_unresolved = false;
        let mut scc_unknown = false;
        let mut scc_dynamic = false;
        let mut best_exit: Option<(usize, u64, u64)> = None;

        for (local_idx, &u) in scc.iter().enumerate() {
            rank_buf[u] = local_idx;
            scc_unresolved |= self.has_unresolved_indirect[u];
            scc_unknown |= self.has_unknown_frame[u];
            scc_dynamic |= self.has_dynamic_stack[u];
            for &(v, kind) in &self.adj[u] {
                if partition.node_scc[v] != scc_id {
                    let child = memo[v].unwrap();
                    scc_unresolved |= child.unresolved_indirect;
                    scc_unknown |= child.has_unknown_frame;
                    scc_dynamic |= child.has_dynamic_stack;
                    let (eu, el) = if is_tricore {
                        kind.tricore_csa_cost()
                    } else {
                        (0, 0)
                    };
                    let path_csa = eu
                        .saturating_add(child.upper_csa)
                        .saturating_add(el)
                        .saturating_add(child.lower_csa);
                    let replace = match best_exit {
                        None => true,
                        Some((_, best_stack, best_csa)) => {
                            (child.stack_bytes, path_csa) > (best_stack, best_csa)
                        }
                    };
                    if replace {
                        best_exit = Some((local_idx, child.stack_bytes, path_csa));
                    }
                }
            }
        }

        // Build an acyclic evaluation order over the cyclic SCC:
        // - If the SCC has cross-SCC exits, run an iterative DFS on the
        //   reverse intra-SCC graph from `exit_root` and reverse its
        //   post-order so `exit_root` is evaluated first and every member
        //   node preserves a simple path to the best exit.
        // - Otherwise, run an iterative forward DFS from `scc[0]` and use its
        //   post-order directly.
        let mut eval_order = Vec::with_capacity(m);
        if let Some((exit_local, _, _)) = best_exit {
            let mut rev_adj = vec![Vec::new(); m];
            for (u_local, &u) in scc.iter().enumerate() {
                for &(v, _) in &self.adj[u] {
                    if v != u && partition.node_scc[v] == scc_id {
                        let v_local = rank_buf[v];
                        rev_adj[v_local].push(u_local);
                    }
                }
            }
            let mut visited = vec![false; m];
            let mut dfs_stack = vec![(exit_local, 0usize)];
            visited[exit_local] = true;
            while let Some(&mut (cur, ref mut ei)) = dfs_stack.last_mut() {
                if *ei < rev_adj[cur].len() {
                    let next = rev_adj[cur][*ei];
                    *ei += 1;
                    if !visited[next] {
                        visited[next] = true;
                        dfs_stack.push((next, 0));
                    }
                } else {
                    dfs_stack.pop();
                    eval_order.push(scc[cur]);
                }
            }
            eval_order.reverse();
        } else {
            let mut visited = vec![false; m];
            let mut dfs_stack = vec![(0usize, 0usize)];
            visited[0] = true;
            while let Some(&mut (cur_local, ref mut ei)) = dfs_stack.last_mut() {
                let u = scc[cur_local];
                if *ei < self.adj[u].len() {
                    let (v, _) = self.adj[u][*ei];
                    *ei += 1;
                    if v != u && partition.node_scc[v] == scc_id {
                        let v_local = rank_buf[v];
                        if !visited[v_local] {
                            visited[v_local] = true;
                            dfs_stack.push((v_local, 0));
                        }
                    }
                } else {
                    dfs_stack.pop();
                    eval_order.push(u);
                }
            }
        }

        for (r, &u) in eval_order.iter().enumerate() {
            rank_buf[u] = r;
        }

        let mut dp_result = Ok(());
        for &u in &eval_order {
            let u_rank = rank_buf[u];
            let mut acc = NodeAccum::new(self, u, is_tricore);
            for &(v, kind) in &self.adj[u] {
                if v == u {
                    acc.apply_self_loop(kind, is_tricore);
                } else if partition.node_scc[v] != scc_id || rank_buf[v] < u_rank {
                    let child = memo[v].unwrap();
                    if let Err(err) = acc.apply_child(v, kind, child, is_tricore, self.names[u]) {
                        dp_result = Err(err);
                        break;
                    }
                } else if let Err(err) =
                    acc.apply_child(v, kind, CYCLE_MEMO, is_tricore, self.names[u])
                {
                    dp_result = Err(err);
                    break;
                }
            }
            if dp_result.is_err() {
                break;
            }
            match acc.finish(self, u, is_tricore) {
                Ok(mut res) => {
                    res.has_cycle = true;
                    res.unresolved_indirect = scc_unresolved;
                    res.has_unknown_frame = scc_unknown;
                    res.has_dynamic_stack = scc_dynamic;
                    memo[u] = Some(res);
                }
                Err(err) => {
                    dp_result = Err(err);
                    break;
                }
            }
        }

        for &u in scc {
            rank_buf[u] = usize::MAX;
        }
        dp_result
    }

    fn compute_worst_id(
        &self,
        id: usize,
        is_tricore: bool,
        partition: &SccPartition,
        memo: &mut [Option<WorstMemo>],
    ) -> Result<WorstMemo, String> {
        if let Some(cached) = memo[id] {
            return Ok(cached);
        }

        struct SccFrame {
            scc_id: usize,
            node_idx: usize,
            edge_idx: usize,
        }

        let start_scc = partition.node_scc[id];
        let mut scc_stack = vec![SccFrame {
            scc_id: start_scc,
            node_idx: 0,
            edge_idx: 0,
        }];
        let mut scratch_rank: Option<Vec<usize>> = None;

        while !scc_stack.is_empty() {
            let mut next_child_scc = None;
            {
                let frame = scc_stack.last_mut().unwrap();
                let scc_id = frame.scc_id;
                let nodes = &partition.sccs[scc_id];

                while frame.node_idx < nodes.len() {
                    let u = nodes[frame.node_idx];
                    let edges = &self.adj[u];
                    while frame.edge_idx < edges.len() {
                        let (v, _) = edges[frame.edge_idx];
                        frame.edge_idx += 1;
                        let callee_scc = partition.node_scc[v];
                        if callee_scc != scc_id && memo[partition.sccs[callee_scc][0]].is_none() {
                            next_child_scc = Some(callee_scc);
                            break;
                        }
                    }
                    if next_child_scc.is_some() {
                        break;
                    }
                    frame.node_idx += 1;
                    frame.edge_idx = 0;
                }
            }

            if let Some(callee_scc) = next_child_scc {
                scc_stack.push(SccFrame {
                    scc_id: callee_scc,
                    node_idx: 0,
                    edge_idx: 0,
                });
            } else {
                let finished_scc = scc_stack.pop().unwrap().scc_id;
                self.compute_scc_memo(
                    finished_scc,
                    is_tricore,
                    partition,
                    memo,
                    &mut scratch_rank,
                )?;
            }
        }

        Ok(memo[id].unwrap())
    }

    pub(super) fn reconstruct_chain(
        &self,
        start: usize,
        memo: &[Option<WorstMemo>],
    ) -> Vec<String> {
        let mut chain = Vec::new();
        let mut visited = vec![0u64; self.names.len().div_ceil(64)];
        let mut cur = Some(start);
        while let Some(id) = cur {
            let word = id / 64;
            let bit = 1u64 << (id % 64);
            if (visited[word] & bit) != 0 {
                break;
            }
            visited[word] |= bit;
            chain.push(self.names[id].to_string());
            cur = memo[id].and_then(|m| m.best_callee);
        }
        chain
    }

    pub(super) fn compute_worst_root(
        &self,
        name: &str,
        is_tricore: bool,
        partition: &SccPartition,
        memo: &mut [Option<WorstMemo>],
    ) -> Result<WorstResult, String> {
        let Some(&id) = self.name_to_id.get(name) else {
            return Ok(WorstResult {
                stack_bytes: 0,
                upper_csa: 0,
                lower_csa: 0,
                chain: vec![name.to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            });
        };
        let res = self.compute_worst_id(id, is_tricore, partition, memo)?;
        let chain = self.reconstruct_chain(id, memo);
        Ok(WorstResult {
            stack_bytes: res.stack_bytes,
            upper_csa: res.upper_csa,
            lower_csa: res.lower_csa,
            chain,
            has_cycle: res.has_cycle,
            unresolved_indirect: res.unresolved_indirect,
            has_unknown_frame: res.has_unknown_frame,
            has_dynamic_stack: res.has_dynamic_stack,
        })
    }

    pub(super) fn compute_worst_root_bounded(
        &self,
        name: &str,
        is_tricore: bool,
        scc_partition: &SccPartition,
        memo: &mut [Option<WorstMemo>],
        rec_ctx: &RecursionBoundsCtx,
        scratch: &mut WorstScratch,
    ) -> Result<WorstResult, String> {
        if !rec_ctx.has_any_bounded {
            return self.compute_worst_root(name, is_tricore, scc_partition, memo);
        }
        let Some(&start_id) = self.name_to_id.get(name) else {
            return Ok(WorstResult {
                stack_bytes: 0,
                upper_csa: 0,
                lower_csa: 0,
                chain: vec![name.to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            });
        };

        if let Some(cached) = scratch.memo[start_id] {
            let chain = self
                .reconstruct_chain_ids(start_id, scratch)
                .into_iter()
                .map(|id| self.names[id].to_string())
                .collect();
            return Ok(WorstResult {
                stack_bytes: cached.stack_bytes,
                upper_csa: cached.upper_csa,
                lower_csa: cached.lower_csa,
                chain,
                has_cycle: cached.has_cycle,
                unresolved_indirect: cached.unresolved_indirect,
                has_unknown_frame: cached.has_unknown_frame,
                has_dynamic_stack: cached.has_dynamic_stack,
            });
        }

        struct BoundedFrame {
            id: usize,
            depth: usize,
            min_backedge_depth: usize,
            next_edge: usize,
            best_child_stack: u64,
            best_child_stack_csa: u64,
            best_child_upper_csa: u64,
            best_child_lower_csa: u64,
            best_child_chain: Vec<usize>,
            has_cycle: bool,
            unresolved: bool,
            has_unknown: bool,
            has_dynamic: bool,
        }

        let make_frame = |node_id: usize, depth: usize| -> BoundedFrame {
            let (best_child_upper_csa, best_child_lower_csa) = if is_tricore {
                let u = self.unbound_indirect_csa[node_id];
                let e = self.external_edge_csa[node_id];
                if e.0 + e.1 > u.0 + u.1 { e } else { u }
            } else {
                (0, 0)
            };
            BoundedFrame {
                id: node_id,
                depth,
                min_backedge_depth: usize::MAX,
                next_edge: 0,
                best_child_stack: 0,
                best_child_stack_csa: 0,
                best_child_upper_csa,
                best_child_lower_csa,
                best_child_chain: Vec::new(),
                has_cycle: false,
                unresolved: self.has_unresolved_indirect[node_id],
                has_unknown: self.has_unknown_frame[node_id],
                has_dynamic: self.has_dynamic_stack[node_id],
            }
        };

        let apply_child = |parent: &mut BoundedFrame,
                           kind: CallEdgeKind,
                           child: WorstMemo,
                           child_chain: Vec<usize>,
                           parent_name: &str|
         -> Result<(), String> {
            let (edge_upper, edge_lower) = if is_tricore {
                kind.tricore_csa_cost()
            } else {
                (0, 0)
            };
            parent.has_cycle |= child.has_cycle;
            parent.unresolved |= child.unresolved_indirect;
            parent.has_unknown |= child.has_unknown_frame;
            parent.has_dynamic |= child.has_dynamic_stack;

            let path_upper = edge_upper.checked_add(child.upper_csa).ok_or_else(|| {
                format!("CSA frame count overflow while analyzing '{parent_name}'")
            })?;
            let path_lower = edge_lower.checked_add(child.lower_csa).ok_or_else(|| {
                format!("CSA frame count overflow while analyzing '{parent_name}'")
            })?;
            let path_csa = path_upper.checked_add(path_lower).ok_or_else(|| {
                format!("CSA frame count overflow while analyzing '{parent_name}'")
            })?;

            if path_csa > parent.best_child_upper_csa + parent.best_child_lower_csa {
                parent.best_child_upper_csa = path_upper;
                parent.best_child_lower_csa = path_lower;
            }
            if child.stack_bytes > parent.best_child_stack
                || (child.stack_bytes == parent.best_child_stack
                    && path_csa > parent.best_child_stack_csa)
            {
                parent.best_child_stack = child.stack_bytes;
                parent.best_child_stack_csa = path_csa;
                parent.best_child_chain = child_chain;
            }
            Ok(())
        };

        scratch.active_count[start_id] = 1;
        scratch.active_depth[start_id] = Some(0);
        let mut frames = vec![make_frame(start_id, 0)];

        let result: Result<WorstResult, String> = (|| {
            loop {
                let frame = frames.last_mut().unwrap();
                let node_id = frame.id;
                if frame.next_edge < self.adj[node_id].len() {
                    let (callee_id, kind) = self.adj[node_id][frame.next_edge];
                    frame.next_edge += 1;

                    if rec_ctx.in_bounded_scc[callee_id] {
                        if scc_partition.node_scc[node_id] != scc_partition.node_scc[callee_id]
                            && let Some(cached) = scratch.memo[callee_id]
                        {
                            let cached_chain = self.reconstruct_chain_ids(callee_id, scratch);
                            apply_child(frame, kind, cached, cached_chain, self.names[node_id])?;
                            continue;
                        }
                        if let Some(limit) = rec_ctx.bounds[callee_id]
                            && scratch.active_count[callee_id] >= limit
                        {
                            continue;
                        }
                        let next_depth = frame.depth + 1;
                        scratch.active_count[callee_id] += 1;
                        if scratch.active_depth[callee_id].is_none() {
                            scratch.active_depth[callee_id] = Some(next_depth);
                        }
                        frames.push(make_frame(callee_id, next_depth));
                        continue;
                    }

                    if callee_id == node_id {
                        let (edge_upper, edge_lower) = if is_tricore {
                            kind.tricore_csa_cost()
                        } else {
                            (0, 0)
                        };
                        frame.has_cycle = true;
                        frame.min_backedge_depth = frame.min_backedge_depth.min(frame.depth);
                        if edge_upper + edge_lower
                            > frame.best_child_upper_csa + frame.best_child_lower_csa
                        {
                            frame.best_child_upper_csa = edge_upper;
                            frame.best_child_lower_csa = edge_lower;
                        }
                        continue;
                    }

                    if let Some(cached) = scratch.memo[callee_id] {
                        let cached_chain = self.reconstruct_chain_ids(callee_id, scratch);
                        apply_child(frame, kind, cached, cached_chain, self.names[node_id])?;
                    } else if let Some(anc_depth) = scratch.active_depth[callee_id] {
                        frame.min_backedge_depth = frame.min_backedge_depth.min(anc_depth);
                        const CYCLE_MEMO: WorstMemo = WorstMemo {
                            stack_bytes: 0,
                            upper_csa: 0,
                            lower_csa: 0,
                            best_callee: None,
                            has_cycle: true,
                            unresolved_indirect: false,
                            has_unknown_frame: false,
                            has_dynamic_stack: false,
                        };
                        apply_child(frame, kind, CYCLE_MEMO, Vec::new(), self.names[node_id])?;
                    } else {
                        let next_depth = frame.depth + 1;
                        scratch.active_count[callee_id] += 1;
                        scratch.active_depth[callee_id] = Some(next_depth);
                        frames.push(make_frame(callee_id, next_depth));
                    }
                } else {
                    let frame = frames.pop().unwrap();
                    scratch.active_count[frame.id] -= 1;
                    if scratch.active_count[frame.id] == 0 {
                        scratch.active_depth[frame.id] = None;
                    }
                    let node_name = self.names[frame.id];

                    let self_lower_csa = if is_tricore && self.has_svlcx[frame.id] {
                        1u64
                    } else {
                        0u64
                    };
                    let total_stack = self.frame_bytes[frame.id]
                        .checked_add(frame.best_child_stack)
                        .ok_or_else(|| {
                            format!("stack usage overflow while analyzing '{node_name}'")
                        })?;
                    let total_lower = self_lower_csa
                        .checked_add(frame.best_child_lower_csa)
                        .ok_or_else(|| {
                            format!("CSA frame count overflow while analyzing '{node_name}'")
                        })?;
                    frame
                        .best_child_upper_csa
                        .checked_add(total_lower)
                        .ok_or_else(|| {
                            format!("CSA frame count overflow while analyzing '{node_name}'")
                        })?;

                    let best_callee = frame.best_child_chain.first().copied();
                    let res = WorstMemo {
                        stack_bytes: total_stack,
                        upper_csa: frame.best_child_upper_csa,
                        lower_csa: total_lower,
                        best_callee,
                        has_cycle: frame.has_cycle,
                        unresolved_indirect: frame.unresolved,
                        has_unknown_frame: frame.has_unknown,
                        has_dynamic_stack: frame.has_dynamic,
                    };

                    let mut full_chain = Vec::with_capacity(1 + frame.best_child_chain.len());
                    full_chain.push(frame.id);
                    full_chain.extend_from_slice(&frame.best_child_chain);

                    if frame.min_backedge_depth > frame.depth {
                        if !rec_ctx.in_bounded_scc[frame.id] {
                            scratch.memo[frame.id] = Some(res);
                        } else if frames.last().is_none_or(|parent| {
                            scc_partition.node_scc[parent.id] != scc_partition.node_scc[frame.id]
                        }) {
                            scratch.memo[frame.id] = Some(res);
                            scratch.bounded_entry_chains[frame.id] = Some(full_chain.clone());
                        }
                    }

                    if let Some(parent) = frames.last_mut() {
                        if frame.min_backedge_depth < frame.depth {
                            parent.min_backedge_depth =
                                parent.min_backedge_depth.min(frame.min_backedge_depth);
                        }
                        let (_, kind) = self.adj[parent.id][parent.next_edge - 1];
                        apply_child(parent, kind, res, full_chain, self.names[parent.id])?;
                    } else {
                        let chain = full_chain
                            .into_iter()
                            .map(|id| self.names[id].to_string())
                            .collect();
                        return Ok(WorstResult {
                            stack_bytes: res.stack_bytes,
                            upper_csa: res.upper_csa,
                            lower_csa: res.lower_csa,
                            chain,
                            has_cycle: res.has_cycle,
                            unresolved_indirect: res.unresolved_indirect,
                            has_unknown_frame: res.has_unknown_frame,
                            has_dynamic_stack: res.has_dynamic_stack,
                        });
                    }
                }
            }
        })();

        if result.is_err() {
            for f in &frames {
                scratch.active_count[f.id] = 0;
                scratch.active_depth[f.id] = None;
            }
        }
        result
    }

    fn reconstruct_chain_ids(&self, start: usize, scratch: &mut WorstScratch) -> Vec<usize> {
        let mut chain = Vec::new();
        let visit_stamp = scratch.next_visit_gen();
        let mut cur = Some(start);
        while let Some(id) = cur {
            if let Some(entry_chain) = &scratch.bounded_entry_chains[id] {
                chain.extend_from_slice(entry_chain);
                break;
            }
            if scratch.visit_gen[id] == visit_stamp {
                break;
            }
            scratch.visit_gen[id] = visit_stamp;
            chain.push(id);
            cur = scratch.memo[id].and_then(|m| m.best_callee);
        }
        chain
    }
}

pub(super) struct RecursionBoundsCtx {
    pub(super) bounds: Vec<Option<u32>>,
    pub(super) in_bounded_scc: Vec<bool>,
    pub(super) has_any_bounded: bool,
}

impl RecursionBoundsCtx {
    pub(super) fn build(
        graph: &CallGraph<'_>,
        recursion_bounds: &BTreeMap<String, u32>,
        in_bounded_scc: Vec<bool>,
    ) -> Self {
        let mut bounds = vec![None; graph.len()];
        for (sym, &limit) in recursion_bounds {
            if let Some(&id) = graph.name_to_id.get(sym.as_str()) {
                bounds[id] = Some(limit);
            }
        }
        let has_any_bounded = in_bounded_scc.iter().any(|&b| b);
        Self {
            bounds,
            in_bounded_scc,
            has_any_bounded,
        }
    }
}

pub(super) struct WorstScratch {
    pub(super) memo: Vec<Option<WorstMemo>>,
    pub(super) bounded_entry_chains: Vec<Option<Vec<usize>>>,
    pub(super) active_count: Vec<u32>,
    pub(super) active_depth: Vec<Option<usize>>,
    pub(super) visit_gen: Vec<u32>,
    pub(super) current_gen: u32,
}

impl WorstScratch {
    pub(super) fn new(len: usize) -> Self {
        Self {
            memo: vec![None; len],
            bounded_entry_chains: vec![None; len],
            active_count: vec![0; len],
            active_depth: vec![None; len],
            visit_gen: vec![0; len],
            current_gen: 0,
        }
    }

    fn next_visit_gen(&mut self) -> u32 {
        self.current_gen = self.current_gen.wrapping_add(1);
        if self.current_gen == 0 {
            self.visit_gen.fill(0);
            self.current_gen = 1;
        }
        self.current_gen
    }
}

pub(super) fn collect_reachable(
    roots: &[String],
    funcs: &BTreeMap<String, FuncInfo>,
) -> BTreeSet<String> {
    let mut visited = BTreeSet::new();
    let mut stack: Vec<String> = roots.to_vec();
    while let Some(cur) = stack.pop() {
        if !visited.insert(cur.clone()) {
            continue;
        }
        if let Some(fi) = funcs.get(&cur) {
            for edge in &fi.direct_calls {
                if !visited.contains(&edge.target) {
                    stack.push(edge.target.clone());
                }
            }
            for callee in &fi.bound_indirect_callees {
                if !visited.contains(callee) {
                    stack.push(callee.clone());
                }
            }
        }
    }
    visited
}
