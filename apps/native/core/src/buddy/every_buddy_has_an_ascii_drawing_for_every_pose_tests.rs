use super::*;
use std::collections::HashSet;

const POSES: [Pose; 12] = [
    Pose::Stand, Pose::Blink, Pose::Joy, Pose::Sleep, Pose::WaveLow, Pose::WaveHigh, Pose::Jump, Pose::Sad, Pose::TypeLeft, Pose::TypeRight, Pose::Ask, Pose::Think,
];

#[test]
fn every_drawing_is_plain_ascii_of_one_size_with_room_for_its_arms() {
    for (id, drawing) in DRAWINGS {
        for line in &drawing[1..5] {
            assert!(line.starts_with(' ') && line.ends_with(' '), "{id}: no room for an arm in {line:?}");
        }
        for pose in POSES {
            for line in lines(id, pose).expect("a drawing") {
                assert!(line.is_ascii() && line.chars().count() == COLUMNS, "{id} {pose:?}: {line:?}");
                assert!(!line.contains(['1', '2', '3']), "{id} {pose:?}: a mark is left in {line:?}");
            }
        }
    }
    assert_eq!(lines("rocky", Pose::Stand), None);
}

#[test]
fn a_buddys_poses_can_be_told_apart() {
    for (id, _) in DRAWINGS {
        // Joy is also the pose of a jump.
        let different: HashSet<_> = POSES.iter().map(|pose| lines(id, *pose)).collect();
        assert_eq!(different.len(), POSES.len() - 1, "{id}");
    }
}
