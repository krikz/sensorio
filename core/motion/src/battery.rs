//! Сколько осталось в аккумуляторе — по его напряжению: одинаково у датчика в объявлении и у телефона на экране.

/// Литий-полимерный под нагрузкой в несколько миллиампер: мВ и сколько осталось, %. Посередине он почти не меняется, а
/// под конец падает быстро, и прямая линия врала бы вдвое.
const DISCHARGE: [(u16, u8); 7] = [(4150, 100), (3980, 80), (3850, 60), (3770, 40), (3700, 20), (3600, 8), (3400, 0)];

/// Заряд, %. Ноль милливольт — плата мерить не умеет: `None`.
pub fn percent(millivolts: u16) -> Option<u8> {
    if millivolts == 0 {
        return None;
    }
    let Some(at) = DISCHARGE.iter().position(|(level, _)| millivolts >= *level) else { return Some(0) };
    let (low, least) = DISCHARGE[at];
    let Some((high, most)) = at.checked_sub(1).map(|at| DISCHARGE[at]) else { return Some(least) };
    let more = u32::from(millivolts - low) * u32::from(most - least) / u32::from(high - low);
    Some(least + more as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_discharge_and_not_a_straight_line() {
        let told = [4300, 4150, 3980, 3915, 3735, 3700, 3600, 3400, 3100].map(percent);
        assert_eq!(told, [100, 100, 80, 70, 30, 20, 8, 0, 0].map(Some));
        assert_eq!(percent(0), None);
        assert!((3400..4200).all(|millivolts| percent(millivolts) <= percent(millivolts + 1)));
    }
}
