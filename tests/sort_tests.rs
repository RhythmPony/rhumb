// 排序修复测试：数字 < 文字 < 空值，是真正的全序；稳定；不会因混合内容 panic
use rhumb::sort::stable_sort;

fn rows(values: &[&str]) -> Vec<(usize, Vec<String>)> {
    values.iter().enumerate().map(|(i, v)| (i + 2, vec![v.to_string()])).collect()
}

fn order(r: &[(usize, Vec<String>)]) -> Vec<String> {
    r.iter().map(|x| x.1[0].clone()).collect()
}

#[test]
fn numbers_sort_numerically() {
    let mut r = rows(&["10", "9", "2", "-1", "2.5"]);
    stable_sort(&mut r, 0);
    assert_eq!(order(&r), ["-1", "2", "2.5", "9", "10"]);
}

#[test]
fn numbers_then_text_then_empty() {
    let mut r = rows(&["b", "", "10", "A", "9", " "]);
    stable_sort(&mut r, 0);
    // 数字在前（按数值），文字居中（忽略大小写），空值（含纯空白）在最后且保持原有相对顺序
    assert_eq!(order(&r), ["9", "10", "A", "b", "", " "]);
}

#[test]
fn mixed_content_that_used_to_form_a_cycle_does_not_panic() {
    // 旧实现里 "9"<"10"（数值）、"10"<"1a"（字符串）、"1a"<"9"（字符串）会形成环
    let mut r = rows(&["9", "10", "1a", "9", "10", "1a", "nan", "inf", "7", "x"]);
    for _ in 0..50 {
        // 反复打乱并排序，确认任何顺序下都不 panic
        r.reverse();
        r.rotate_left(3);
        stable_sort(&mut r, 0);
    }
    let o = order(&r);
    assert_eq!(&o[..4], ["7", "9", "9", "10"]);
}

#[test]
fn nan_and_inf_are_treated_as_text() {
    let mut r = rows(&["nan", "5", "inf"]);
    stable_sort(&mut r, 0);
    assert_eq!(order(&r), ["5", "inf", "nan"]);
}

#[test]
fn sort_is_stable() {
    // 键相同的行保持原有顺序（用源行号验证）
    let mut r: Vec<(usize, Vec<String>)> = vec![
        (2, vec!["1".into(), "a".into()]),
        (3, vec!["1".into(), "b".into()]),
        (4, vec!["0".into(), "c".into()]),
        (5, vec!["1".into(), "d".into()]),
    ];
    stable_sort(&mut r, 0);
    assert_eq!(r.iter().map(|x| x.0).collect::<Vec<_>>(), [4, 2, 3, 5]);
}

#[test]
fn zero_and_negative_zero_are_equal_and_stable() {
    let mut r = rows(&["0", "-0", "0.0"]);
    stable_sort(&mut r, 0);
    assert_eq!(order(&r), ["0", "-0", "0.0"]);
}

#[test]
fn short_rows_are_treated_as_empty() {
    // 行比排序列下标短：当作空值排在最后，不 panic
    let mut r: Vec<(usize, Vec<String>)> = vec![(2, vec![]), (3, vec!["a".into(), "5".into()]), (4, vec!["b".into(), "1".into()])];
    stable_sort(&mut r, 1);
    assert_eq!(r.iter().map(|x| x.0).collect::<Vec<_>>(), [4, 3, 2]);
}

#[test]
fn large_random_mixed_data_sorts_without_panic_and_in_tier_order() {
    // 旧实现在这类较大的混排数据上会 panic（比较函数不是全序）；新实现必须稳定通过，并且结果满足 数字 < 文字 < 空值
    let pool = ["9", "10", "1a", "100", "2b", "a", "B", "7", "nan", "", "33", "3x", "0.5", "x1", "5", "inf", " "];
    let mut seed: u64 = 12345;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };
    let tier = |s: &str| -> u8 {
        let t = s.trim();
        if t.is_empty() {
            2
        } else if t.parse::<f64>().map(|x| x.is_finite()).unwrap_or(false) {
            0
        } else {
            1
        }
    };
    for _ in 0..300 {
        let n = 50 + next() % 400;
        let mut r: Vec<(usize, Vec<String>)> = (0..n).map(|i| (i + 2, vec![pool[next() % pool.len()].to_string()])).collect();
        stable_sort(&mut r, 0);
        let tiers: Vec<u8> = r.iter().map(|x| tier(&x.1[0])).collect();
        assert!(tiers.windows(2).all(|w| w[0] <= w[1]), "类别顺序错误");
        // 数字档内部必须按数值升序
        let nums: Vec<f64> = r.iter().filter(|x| tier(&x.1[0]) == 0).map(|x| x.1[0].trim().parse().unwrap()).collect();
        assert!(nums.windows(2).all(|w| w[0] <= w[1]), "数值顺序错误");
    }
}
