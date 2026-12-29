//! What Dogleg knows about each ship in the Hangar, brought together from its
//! other records: the game's logs, the earnings, the incidents and the things
//! left on board. Nothing is saved here and no owner is inferred. Records that
//! name only a kind of ship count for every entry of that kind.
use crate::{App, career, control::Access, earnings, incidents, inventory, jobs};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

/// The latest payments sent for each ship. The sums hold all of them.
const ROWS: usize = 40;

/// All records about one class of ship.
#[derive(Default)]
struct Kind {
    /// The name the records give it.
    name: String,
    class: String,
    log: Option<career::Flown>,
    money: Vec<jobs::Entry>,
    claims: Vec<i64>,
    lost: Vec<Value>,
    rented: Vec<Value>,
}
impl Kind {
    /// Income and costs by what they were for, the largest first.
    fn groups(&self, cost: bool) -> Vec<Value> {
        let mut by: BTreeMap<&str, (i64, usize)> = BTreeMap::new();
        for e in self.money.iter().filter(|e| e.cost == cost) {
            let g = by.entry(&e.group).or_default();
            *g = (g.0 + e.amount.abs(), g.1 + 1);
        }
        let mut list: Vec<_> = by.into_iter().collect();
        list.sort_by_key(|(_, g)| std::cmp::Reverse(g.0));
        list.into_iter().map(|(name, (sum, n))| json!({"name":name,"sum":sum,"n":n})).collect()
    }
    fn view(&self, tz: i64) -> Value {
        let sum = |cost| self.money.iter().filter(|e| e.cost == cost).map(|e| e.amount).sum::<i64>();
        let mut months: BTreeMap<String, (i64, i64, u32)> = BTreeMap::new();
        for e in &self.money {
            let m = months.entry(career::month(e.at, tz)).or_default();
            if e.cost { m.1 -= e.amount } else { m.0 += e.amount }
        }
        for (month, days) in self.log.iter().flat_map(|l| &l.months) {
            months.entry(month.clone()).or_default().2 += days;
        }
        let rows: Vec<_> = self.money.iter().take(ROWS).map(|e| json!({"at":e.at,"amount":e.amount,"label":e.label})).collect();
        json!({
            "log":self.log,
            "money":(!self.money.is_empty()).then(|| json!({"earned":sum(false),"cost":-sum(true),"n":self.money.len(),
                "since":self.money.last().map(|e| e.at),"in":self.groups(false),"out":self.groups(true),"rows":rows})),
            "months":months.iter().map(|(m, v)| json!({"m":m,"earned":v.0,"cost":v.1,"days":v.2})).collect::<Vec<_>>(),
            "claims":self.claims,"lost":self.lost,"rented":self.rented,
        })
    }
}
/// The entries whose ship a storage space or a load of cargo belongs to. The
/// game names these by the model alone, so entries that fit equally well all
/// come back.
fn holds(space: &str, cargo: bool, ships: &[(String, String, String)]) -> Vec<String> {
    let exact: Vec<_> = ships.iter().filter(|s| s.1.eq_ignore_ascii_case(space)).map(|s| s.0.clone()).collect();
    if cargo || !exact.is_empty() {
        return exact;
    }
    let fits = |model: &str| {
        let words: Vec<_> = model.split(' ').collect();
        space.split(' ').filter(|w| words.iter().any(|m| m.eq_ignore_ascii_case(w))).count()
    };
    let near: Vec<_> = ships.iter().filter(|s| inventory::alike(space, &s.1)).map(|s| (fits(&s.1), &s.0)).collect();
    let best = near.iter().map(|n| n.0).max().unwrap_or_default();
    near.into_iter().filter(|n| n.0 == best).map(|n| n.1.clone()).collect()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    /// How many minutes the display's clock is ahead of UTC.
    tz: Option<i64>,
}
fn view(app: &App, tz: i64) -> Value {
    let ships = app.hangar.entries();
    let mut kinds: HashMap<String, Kind> = HashMap::new();
    let mut of = |class: &str, name: &str, put: &mut dyn FnMut(&mut Kind)| {
        let kind = kinds.entry(class.to_ascii_lowercase()).or_default();
        if kind.class.is_empty() {
            kind.class = class.into();
        }
        if kind.name.is_empty() {
            kind.name = name.into();
        }
        put(kind);
    };
    let (money, claims) = app.feed.earnings.by_ship();
    let since = money.last().map(|e| e.at);
    for e in money {
        of(&e.craft.class, &e.craft.ship, &mut |k| k.money.push(e.clone()));
    }
    for (class, at) in claims {
        of(&class, "", &mut |k| k.claims.push(at));
    }
    let (flown, left) = app.career.by_ship(tz, earnings::now());
    for f in flown {
        of(&f.class, "", &mut |k| k.log = Some(f.clone()));
    }
    for (class, lost) in app.feed.incidents.losses() {
        of(&class, "", &mut |k| k.lost.push(lost.clone()));
    }
    for r in app.feed.incidents.rentals().iter().rev() {
        let row = json!({"at":r.at,"price":r.price,"days":r.days,"shop":r.shop});
        of(&r.class, "", &mut |k| k.rented.push(row.clone()));
    }
    let mut aboard: HashMap<String, Vec<Value>> = HashMap::new();
    let stock = app.inventory.view(&app.scan.found());
    for space in stock["ships"].as_array().into_iter().flatten() {
        let ids = holds(space["name"].as_str().unwrap_or_default(), space["cargo"] == true, &ships);
        for id in &ids {
            let mut card = space.clone();
            card["shared"] = json!(ids.len() > 1);
            aboard.entry(id.clone()).or_default().push(card);
        }
    }
    let none = Kind::default();
    let facts: BTreeMap<_, _> = ships
        .iter()
        .map(|(id, _, class)| {
            let same = ships.iter().filter(|s| !class.is_empty() && s.2.eq_ignore_ascii_case(class)).count();
            let mut facts = kinds.get(&class.to_ascii_lowercase()).filter(|_| !class.is_empty()).unwrap_or(&none).view(tz);
            facts["aboard"] = json!(aboard.remove(id).unwrap_or_default());
            // The logs and payments name the kind of ship, not which one.
            facts["same"] = json!(same.max(1));
            (id.clone(), facts)
        })
        .collect();
    let known: BTreeSet<_> = ships.iter().map(|s| s.2.to_ascii_lowercase()).collect();
    let mut others: Vec<_> = kinds.iter().filter(|(class, k)| !known.contains(*class) && (k.log.is_some() || !k.money.is_empty())).collect();
    others.sort_by_key(|(class, k)| (std::cmp::Reverse(k.log.as_ref().map(|l| l.last)), *class));
    let others: Vec<_> = others
        .into_iter()
        .map(|(_, k)| {
            let mut row = k.view(tz);
            row["class"] = json!(k.class);
            row["name"] = json!(if k.name.is_empty() { incidents::ship(app, &k.class) } else { k.name.clone() });
            row
        })
        .collect();
    json!({"facts":facts,"others":others,"left":left,"since":since})
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(ask): Query<Ask>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let tz = ask.tz.unwrap_or(0);
    if !(-840..=840).contains(&tz) {
        return Err(StatusCode::BAD_REQUEST);
    }
    // Adding up a whole career takes a moment.
    tokio::task::spawn_blocking(move || view(&app, tz)).await.map(Json).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storage_finds_its_ship() {
        let ship = |id: &str, model: &str| (id.to_owned(), model.to_owned(), String::new());
        let ships = [
            ship("a", "Drake Clipper Wikelo War Special"),
            ship("b", "Anvil F7C Hornet Mk II"),
            ship("c", "Anvil F7A Hornet Mk II"),
            ship("d", "Esperia Prowler Utility"),
        ];
        assert_eq!(holds("Clipper", false, &ships), ["a"]);
        assert_eq!(holds("Hornet F7C Mk2", false, &ships), ["b"]);
        assert_eq!(holds("Hornet", false, &ships), ["b", "c"]);
        assert_eq!(holds("Prowler CoPilot", false, &ships), ["d"]);
        assert!(holds("Unnamed ship", false, &ships).is_empty());
        // Cargo carries the ship's whole name.
        assert_eq!(holds("Esperia Prowler Utility", true, &ships), ["d"]);
        assert!(holds("Clipper", true, &ships).is_empty());
    }
    #[test]
    fn money_adds_up() {
        let entry = |at, amount: i64, group: &str| jobs::Entry {
            craft: jobs::Craft { class: "A".into(), ship: "A".into() },
            at,
            amount,
            cost: amount < 0,
            group: group.into(),
            label: group.into(),
        };
        // 1 January 2026, noon UTC, and a month before.
        let noon = 1_767_268_800_000;
        let kind = Kind {
            money: vec![entry(noon, 5000, "Contracts"), entry(noon, -700, "Repair"), entry(noon - 31 * 86_400_000, 1000, "Contracts")],
            log: Some(career::Flown { days: 2, months: BTreeMap::from([("2025-12".into(), 2)]), ..Default::default() }),
            ..Default::default()
        };
        let v = kind.view(0);
        assert_eq!((&v["money"]["earned"], &v["money"]["cost"]), (&json!(6000), &json!(700)));
        assert_eq!(v["money"]["in"], json!([{"name":"Contracts","sum":6000,"n":2}]));
        assert_eq!(
            v["months"],
            json!([{"m":"2025-12","earned":1000,"cost":0,"days":2},{"m":"2026-01","earned":5000,"cost":700,"days":0}])
        );
        assert!(Kind::default().view(0)["money"].is_null());
    }
    /// The owner's own records, from a copy of `.local` in the current folder.
    /// `<test program> fleet::tests::local_records --ignored --nocapture`.
    #[test]
    #[ignore = "Needs a copy of the live records"]
    fn local_records() {
        let hangar = crate::hangar::Hangar::open(false);
        let ledger = earnings::Ledger::open(false);
        let career = career::Career::open(false);
        let (money, claims) = ledger.by_ship();
        let (flown, _) = career.by_ship(-360, earnings::now());
        let mut out = BTreeMap::new();
        for (id, _, class) in hangar.entries() {
            let mine = |c: &str| c.eq_ignore_ascii_case(&class);
            let kind = Kind {
                log: flown.iter().find(|f| mine(&f.class)).cloned(),
                money: money.iter().filter(|e| mine(&e.craft.class)).cloned().collect(),
                claims: claims.iter().filter(|c| mine(&c.0)).map(|c| c.1).collect(),
                ..Default::default()
            };
            out.insert(id, kind.view(-360));
        }
        std::fs::write("fleet.json", json!(out).to_string()).unwrap();
    }
}
