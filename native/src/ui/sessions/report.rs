use super::*;

// An interrupted replay has a real score only for its owner. Never draw the
// zero-filled entries for the other players as though these were final scores.
pub(super) fn available(result: &ResultView, side: usize, count: usize) -> bool {
    !result.incomplete
        && (2..=TEAM.len()).contains(&count)
        && side < count
        && result.stats.len() == count
        && result.winner.is_none_or(|winner| winner < count)
}

pub(super) fn player(room: Option<&Room>, side: usize) -> String {
    let members = room
        .into_iter()
        .flat_map(|r| &r.members)
        .filter(|m| m.side == side && !m.observer)
        .collect::<Vec<_>>();
    match members.as_slice() {
        [] => format!("Сторона {}", side + 1),
        [p] => p.name.clone(),
        many => format!(
            "{}  ·  {}",
            messages::side(room.map_or(side, |r| r.deployment.colors[side])),
            many.len()
        ),
    }
}

pub(super) fn draw(ui: &Ui, p: &Pen, rect: Rect, room: Option<&Room>, result: &ResultView, me: usize) {
    let c = p.c;
    let s = rect.height() / 220.;
    let inner = rect.shrink2(vec2(18. * s, 5. * s));
    let header = 38. * s;
    let h = (inner.height() - header) / result.stats.len() as f32;
    let step = inner.width() * 0.72 / 6.;
    let cell = |i: usize, top: f32, height: f32| {
        let right = inner.right() - (5 - i) as f32 * step;
        box_at(right - step + 6. * s, top, step - 12. * s, height)
    };
    p.card(rect);
    let start = inner.left() + 6. * s;
    p.left(
        box_at(start, inner.top(), step, header),
        "Сторона",
        font(14. * s),
        c.soft,
    );
    for (i, (name, hint)) in [
        ("Детали", "Доставлено деталей"),
        ("Рейсы", "Завершено рейсов"),
        ("Собрано", "Собрано дронов"),
        ("Уничтожено", "Уничтожено чужих дронов"),
        ("Потери", "Потеряно своих дронов"),
        ("Урон", "Нанесено урона противникам"),
    ]
    .into_iter()
    .enumerate()
    {
        let at = cell(i, inner.top(), header);
        p.right(at, name, font(14. * s), c.soft);
        p.hit(ui, ("stat-label", i), at, false).on_hover_text(hint);
    }
    for (i, stat) in result.stats.iter().enumerate() {
        let top = inner.top() + header + i as f32 * h;
        let row = box_at(inner.left(), top, inner.width(), h);
        if i == me {
            p.p.rect_filled(row.shrink2(vec2(0., 2. * s)), 6. * s, c.control);
        }
        p.line(row.left_top(), row.right_top(), c.rule);
        let y = row.center().y;
        p.side_mark(
            pos2(start + 10. * s, y),
            10. * s,
            i,
            room.map_or(i, |r| r.deployment.colors[i]),
        );
        let name = player(room, i);
        let winner = result.winner == Some(i);
        let mut right = cell(0, top, h).left() - 10. * s;
        if winner {
            p.icon("trophy", pos2(right - 12. * s, y), 19. * s, c.amber);
            right -= 29. * s;
        }
        if i == me {
            p.right(
                box_at(right - 39. * s, top, 34. * s, h),
                "Вы",
                bold(13. * s),
                c.accent,
            );
            right -= 48. * s;
        }
        let label = box_at(start + 29. * s, top, right - start - 29. * s, h);
        p.fitted_left(label, name.clone(), bold(15. * s), c.text);
        p.hit(
            ui,
            ("stat-player", i),
            box_at(start, top, cell(0, top, h).left() - start, h),
            false,
        )
        .on_hover_text(if winner {
            format!("Победитель — {name}")
        } else {
            name
        });
        for (j, value) in [
            stat.gathered,
            stat.cycles,
            stat.built,
            stat.kills,
            stat.lost,
            stat.damage,
        ]
        .into_iter()
        .enumerate()
        {
            p.right(cell(j, top, h), number(value), mono(15. * s), c.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_scores_for_every_player() {
        for count in 2..=4 {
            let mut r = ResultView {
                tick: 601,
                winner: Some(count - 1),
                stats: vec![Default::default(); count],
                incomplete: false,
            };
            assert!(available(&r, count - 1, count));
            r.winner = None;
            assert!(available(&r, 0, count));
            r.incomplete = true;
            assert!(!available(&r, 0, count));
            r.incomplete = false;
            r.stats.pop();
            assert!(!available(&r, 0, count));
        }
    }
}
