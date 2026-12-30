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

    #[test]
    fn save_extras_match_meta_uid_unique_name_and_preserve_team_slot() {
        let mut save_a = player("101", Some(150.0));
        save_a.name = "Unique Striker".into();
        save_a.team_slot = Some(0);
        let mut save_b = player("102", Some(120.0));
        save_b.name = "Meta Uid Player".into();
        save_b.team_slot = Some(1);
        let mut save_dup1 = player("103", Some(110.0));
        save_dup1.name = "Same Name".into();
        let mut save_dup2 = player("104", Some(115.0));
        save_dup2.name = "Same Name".into();
        let extras = vec![save_a, save_b, save_dup1, save_dup2];

        let csv_by_name = Player {
            id: "n:unique striker".into(),
            name: "unique striker".into(),
            ..Player::default()
        };
        let mut csv_by_meta = Player {
            id: "u102".into(),
            name: "Different Display".into(),
            ..Player::default()
        };
        csv_by_meta.meta.uid = Some("102".into());
        let csv_ambiguous = Player {
            id: "n:same name".into(),
            name: "Same Name".into(),
            ..Player::default()
        };

        let mut squad = vec![csv_by_name, csv_by_meta, csv_ambiguous];
        assert_eq!(fill_save_extras(&mut squad, &extras, false), 2);
        assert_eq!(squad[0].ca, Some(150.0));
        assert_eq!(squad[0].team_slot, Some(0));
        assert_eq!(squad[1].ca, Some(120.0));
        assert_eq!(squad[1].team_slot, Some(1));
        assert_eq!(squad[2].ca, None, "ambiguous names must not enrich blindly");
    }
