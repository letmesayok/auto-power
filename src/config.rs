use super::*;

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Hours(pub u16, pub u16, pub u16, pub u16);
pub fn clock(t: u16) -> String {
    format!("{:02}:{:02}", t / 60, t % 60)
}
fn minutes(s: &str) -> R<u16> {
    let s = s.strip_suffix(":00").filter(|_| s.len() == 8).unwrap_or(s);
    let (h, m) = s.split_once(':').ok_or("时间请填写 HH:mm")?;
    if h.len() > 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return Err("时间请填写 HH:mm".into());
    }
    let (h, m) = (h.parse::<u16>()?, m.parse::<u16>()?);
    if h >= 24 || m >= 60 {
        return Err("时间超出范围".into());
    }
    Ok(h * 60 + m)
}
impl Hours {
    pub fn parse(n: &str, d: &str, s: &str, l: &str) -> R<Self> {
        let h = Self(minutes(n)?, minutes(d)?, s.parse()?, l.parse()?);
        if h.0 == h.1 {
            return Err("开始时间和恢复时间不能相同".into());
        }
        if !(1..=60).contains(&h.2) || h.3 > 60 {
            return Err("夜间熄屏须为 1–60 分钟，白天锁屏须为 0–60 分钟".into());
        }
        Ok(h)
    }
    pub fn low(self, t: u16, locked: bool) -> bool {
        locked
            || if self.0 < self.1 {
                (self.0..self.1).contains(&t)
            } else {
                t >= self.0 || t < self.1
            }
    }
    pub fn next(self, t: u16) -> String {
        let n = if self.low(t, false) { self.1 } else { self.0 };
        format!("{} {}", if n <= t { "明天" } else { "今天" }, clock(n))
    }
}
pub struct State {
    pub orig: String,
    pub day: String,
    pub night: String,
    pub h: Hours,
    pub legacy: bool,
}
impl State {
    pub fn task(&self) -> String {
        format!("LocalAutoPower-{}", self.night)
    }
    pub fn xml(&self) -> String {
        format!("<AutoPower><Original>{}</Original><Day>{}</Day><Night>{}</Night><NightStart>{}:00</NightStart><DayStart>{}:00</DayStart><ScreenMinutes>{}</ScreenMinutes><DayLockMinutes>{}</DayLockMinutes></AutoPower>",self.orig,self.day,self.night,clock(self.h.0),clock(self.h.1),self.h.2,self.h.3)
    }
    pub fn parse(s: &str) -> R<Self> {
        let doc = roxmltree::Document::parse(s.trim_start_matches('\u{feff}'))?;
        let root = doc.root_element();
        if !root.has_tag_name("AutoPower") {
            return Err("配置格式错误".into());
        }
        let field = |k: &str| {
            root.children()
                .find(|n| n.has_tag_name(k))
                .and_then(|n| n.text())
        };
        let get = |k: &str| field(k).ok_or_else(|| format!("配置缺少 {k}"));
        let id = |k: &str| -> R<String> {
            let v = get(k)?.to_ascii_lowercase();
            if v.len() != 36
                || !v.bytes().enumerate().all(|(i, b)| {
                    if [8, 13, 18, 23].contains(&i) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit()
                    }
                })
            {
                return Err("方案 ID 无效".into());
            }
            Ok(v)
        };
        let (orig, day, night) = (id("Original")?, id("Day")?, id("Night")?);
        if orig == day || orig == night || day == night {
            return Err("电源方案重复".into());
        }
        let l = field("DayLockMinutes");
        Ok(Self {
            orig,
            day,
            night,
            h: Hours::parse(
                get("NightStart")?,
                get("DayStart")?,
                get("ScreenMinutes")?,
                l.unwrap_or("0"),
            )?,
            legacy: l.is_none(),
        })
    }
    pub fn load(path: &Path) -> R<Option<Self>> {
        if !path.try_exists()? {
            return Ok(None);
        }
        Ok(Some(Self::parse(&fs::read_to_string(path)?)?))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overnight() {
        let h = Hours(1260, 480, 5, 0);
        for t in 0..1440 {
            assert_eq!(h.low(t, false), !(480..1260).contains(&t));
            assert!(h.low(t, true))
        }
        assert_eq!(h.next(1260), "明天 08:00");
    }
    #[test]
    fn same_day() {
        let h = Hours(60, 300, 5, 0);
        for t in 0..1440 {
            assert_eq!(h.low(t, false), (60..300).contains(&t))
        }
    }
    #[test]
    fn invalid() {
        for (n, s, l) in [
            ("24:00", "5", "0"),
            ("01:60", "5", "0"),
            ("08:00", "1", "0"),
            ("21:00", "0", "0"),
            ("21:00", "5", "61"),
        ] {
            assert!(Hours::parse(n, "08:00", s, l).is_err())
        }
    }
    #[test]
    fn config() {
        let a = State {
            orig: guid(),
            day: guid(),
            night: guid(),
            h: Hours(1260, 480, 5, 0),
            legacy: false,
        };
        let x = a.xml();
        assert_eq!(State::parse(&x).unwrap().xml(), x);
        assert!(State::parse(&x.replace(&a.day, &a.orig)).is_err());
        assert!(
            State::parse(&x.replace("<DayLockMinutes>0</DayLockMinutes>", ""))
                .unwrap()
                .legacy
        )
    }
}
