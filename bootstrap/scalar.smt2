(set-logic ALL)
(set-option :timeout 5000)
(declare-datatypes () ((R (mk (val Int) (safe Bool) (defined Bool) (admitted Bool) (given Bool)))))
(define-fun num ((v Int)) R (mk v true true true true))
(define-fun invalid () R (mk 0 false false false true))
(define-fun truth ((x R)) Bool (= 1 (val x)))
(define-fun holds ((x R)) Bool (and (safe x) (truth x)))
(define-fun inside ((x R) (m Int)) Bool (and (safe x) (<= 0 (val x)) (<= (val x) m)))
(define-fun unpack ((x R)) R (num (div (val x) 2)))
(define-fun first ((x R)) Bool (= (mod (val x) 2) 0))
(define-fun within ((x R) (a Int) (b Int)) Bool
  (ite (= b 0) (inside x a) (and (safe x) (inside (unpack x) (ite (first x) a b)))))
(define-fun pack ((tag Int) (m Int) (x R)) R
  (mk (+ (* (val x) 2) tag) (inside x m) true true (given x)))
(define-fun inspect ((input R) (a R) (b R)) R
  (let ((r (ite (first input) a b))) (mk (val r) (and (safe input) (safe r)) true true (and (given input) (given r)))))
(define-fun finish ((domain Bool) (p R) (body R) (post R)) R
  (mk (val body) (and domain (holds p) (safe body) (holds post))
      (and domain (safe p)) (and domain (holds p))
      (and (given p) (=> (and domain (holds p)) (and (given body) (given post))))))
(define-fun assume ((a Int) (b Int) (domain Bool) (args Bool) (p R) (r R) (post R)) R
  (let ((valid (and domain (holds p))))
    (mk (val r) valid true true
        (and args (=> domain (given p))
             (=> valid (and (within r a b) (given post) (holds post)))))))
(define-fun smaller ((old R) (next R) (m Int) (fact R)) R
  (let ((valid (and (admitted fact) (< (val next) (val old)))))
    (mk (val fact) valid true true (and (given fact) (=> valid (and (safe fact) (inside fact m)))))))
(define-fun pred ((p Bool) (ok Bool) (facts Bool)) R (mk (ite p 1 0) ok true true facts))
(define-fun facts ((x R) (y R)) Bool (and (given x) (given y)))
(define-fun both ((x R) (y R)) Bool (and (safe x) (safe y)))
(define-fun b33 ((x R)) R (pred (not (truth x)) (safe x) (given x)))
(define-fun b9766 ((x R) (y R)) R (pred (and (truth x) (truth y)) (and (safe x) (=> (truth x) (safe y))) (facts x y)))
(define-fun b31868 ((x R) (y R)) R (pred (or (truth x) (truth y)) (and (safe x) (=> (not (truth x)) (safe y))) (facts x y)))
(define-fun b26982 ((p R) (x R) (y R)) R
  (let ((r (ite (truth p) x y))) (mk (val r) (and (safe p) (safe r)) true true (facts p r))))
(define-fun b15677 ((x R) (y R)) R (pred (= (val x) (val y)) (both x y) (facts x y)))
(define-fun b8509 ((x R) (y R)) R (pred (distinct (val x) (val y)) (both x y) (facts x y)))
(define-fun b60 ((x R) (y R)) R (pred (< (val x) (val y)) (both x y) (facts x y)))
(define-fun b62 ((x R) (y R)) R (pred (> (val x) (val y)) (both x y) (facts x y)))
(define-fun b15421 ((x R) (y R)) R (pred (<= (val x) (val y)) (both x y) (facts x y)))
(define-fun b15933 ((x R) (y R)) R (pred (>= (val x) (val y)) (both x y) (facts x y)))
(define-fun checked ((m Int) (v Int) (ok Bool) (assumptions Bool)) R
  (mk v (and ok (or (= m 0) (and (<= 0 v) (<= v m)))) true true assumptions))
(define-fun narrow ((x R)) R (checked 255 (val x) (safe x) (given x)))
(define-fun b43 ((m Int) (x R) (y R)) R (checked m (+ (val x) (val y)) (both x y) (facts x y)))
(define-fun b45 ((m Int) (x R) (y R)) R (checked m (- (val x) (val y)) (both x y) (facts x y)))
(define-fun b42 ((m Int) (x R) (y R)) R (checked m (* (val x) (val y)) (both x y) (facts x y)))
(define-fun quot ((x Int) (y Int)) Int
  (let ((q (div (abs x) (abs y)))) (ite (= (< x 0) (< y 0)) q (- q))))
(define-fun b47 ((m Int) (x R) (y R)) R
  (checked m (quot (val x) (val y)) (and (both x y) (distinct 0 (val y))) (facts x y)))
(define-fun b37 ((m Int) (x R) (y R)) R
  (checked m (- (val x) (* (val y) (quot (val x) (val y)))) (and (both x y) (distinct 0 (val y))) (facts x y)))
