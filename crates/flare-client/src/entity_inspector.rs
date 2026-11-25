//! Read-only local entity inspection of an accepted synthetic client view.
use crate::valid_position;
use flare_core::{Entity, EntityId, EntityKind, WORLD_LIMIT};
use flare_sync::{ClientView, MAX_VISIBLE};

pub const MAX_PAGE: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Filter {
    pub kind: Option<EntityKind>,
    pub radius: Option<f32>,
    pub include_self: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub entity: Entity,
    pub distance_squared: f32,
    pub is_self: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cursor {
    tick: u64,
    own: EntityId,
    filter: Filter,
    after: EntityId,
}

#[derive(Debug, PartialEq)]
pub struct Page {
    pub tick: u64,
    pub rows: Vec<Row>,
    pub next: Option<Cursor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectorError {
    NoView,
    InvalidView,
    InvalidFilter,
    InvalidPageSize,
    StaleCursor,
}

/// A borrow prevents changing the view while inspecting it. It never reaches the
/// simulation or requests entities not already replicated to this client.
pub struct Inspector<'a> {
    view: &'a ClientView,
    own: Entity,
    tick: u64,
}

impl<'a> Inspector<'a> {
    pub fn new(view: &'a ClientView, own: EntityId) -> Result<Self, InspectorError> {
        let tick = view.latest_tick().ok_or(InspectorError::NoView)?;
        let entities = view.entities().ok_or(InspectorError::NoView)?;
        let own = *entities.get(&own).ok_or(InspectorError::InvalidView)?;
        if own.kind != EntityKind::Player
            || entities.len() > MAX_VISIBLE
            || entities.iter().any(|(id, e)| {
                id.0 == 0
                    || *id != e.id
                    || !valid_position(e.position)
                    || e.dimension != own.dimension
            })
        {
            return Err(InspectorError::InvalidView);
        }
        Ok(Self { view, own, tick })
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    fn row(&self, entity: Entity) -> Row {
        Row {
            entity,
            distance_squared: self.own.position.distance_squared(entity.position),
            is_self: entity.id == self.own.id,
        }
    }

    /// Exact ID lookup, only in the accepted view.
    pub fn get(&self, id: EntityId) -> Option<Row> {
        self.view
            .entities()?
            .get(&id)
            .copied()
            .map(|entity| self.row(entity))
    }

    /// Stable ascending ID order with bounded allocation; the cursor is tied to
    /// this tick, own entity and filter. Callers discard cursors on reconnect.
    pub fn page(
        &self,
        filter: Filter,
        limit: usize,
        cursor: Option<Cursor>,
    ) -> Result<Page, InspectorError> {
        if !(1..=MAX_PAGE).contains(&limit) {
            return Err(InspectorError::InvalidPageSize);
        }
        if filter
            .radius
            .is_some_and(|r| !r.is_finite() || r < 0.0 || r > WORLD_LIMIT * 4.0)
        {
            return Err(InspectorError::InvalidFilter);
        }
        if cursor.is_some_and(|c| c.tick != self.tick || c.own != self.own.id || c.filter != filter)
        {
            return Err(InspectorError::StaleCursor);
        }
        let radius_squared = filter.radius.map(|r| r * r);
        let mut rows: Vec<Row> = Vec::with_capacity(limit);
        let mut next = None;
        for entity in self.view.entities().expect("inspected view").values() {
            if cursor.is_some_and(|c| entity.id <= c.after)
                || (!filter.include_self && entity.id == self.own.id)
                || filter.kind.is_some_and(|kind| entity.kind != kind)
            {
                continue;
            }
            let row = self.row(*entity);
            if radius_squared.is_some_and(|r| row.distance_squared > r) {
                continue;
            }
            if rows.len() == limit {
                next = Some(Cursor {
                    tick: self.tick,
                    own: self.own.id,
                    filter,
                    after: rows.last().expect("nonempty page").entity.id,
                });
                break;
            }
            rows.push(row);
        }
        Ok(Page {
            tick: self.tick,
            rows,
            next,
        })
    }
}
