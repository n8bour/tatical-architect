    use super::fill_save_extras;
    use ta_core::types::Player;

    fn player(uniq: &str, ca: Option<f32>) -> Player {
        Player { id: uniq.into(), uniq: Some(uniq.into()), ca, ..Player::default() }
    }

    #[test]
    fn save_extras_fill_or_overwrite_by_unique_id() {
        let mut save = player("7", Some(140.0));
        save.pers.insert("professionalism".into(), 18.0);
        save.pos_r.insert("dc".into(), 20.0);
        save.height = Some(190.0);
        let extras = vec![save, player("9", Some(99.0))];

        let mut live = player("7", Some(130.0));
        live.height = Some(188.0);
        let mut squad = vec![live.clone(), player("8", None)];
        assert_eq!(fill_save_extras(&mut squad, &extras, false), 1);
        assert_eq!(squad[0].ca, Some(130.0), "fill mode keeps existing values");
        assert_eq!(squad[0].pers.get("professionalism"), Some(&18.0));
        assert_eq!(squad[0].pos_r.get("dc"), Some(&20.0));
        assert_eq!(squad[1].ca, None, "unmatched players are untouched");

        let mut squad = vec![live];
        assert_eq!(fill_save_extras(&mut squad, &extras, true), 1);
        assert_eq!(squad[0].ca, Some(140.0), "overwrite mode takes the save's CA");
        assert_eq!(squad[0].height, Some(188.0), "live height is never overwritten");
    }
