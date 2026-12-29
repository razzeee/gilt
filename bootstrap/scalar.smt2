(set-logic ALL)
(set-option :timeout 5000)
(declare-datatypes () ((R (make (val Int) (safe Bool) (defined Bool) (admitted Bool) (given Bool)
                                (octets Int) (origin Int) (text (Seq Int))))))
(define-fun emptyText () (Seq Int) (as seq.empty (Seq Int)))
(define-fun mk ((v Int) (s Bool) (d Bool) (a Bool) (g Bool)) R (make v s d a g 0 0 emptyText))
(define-fun keep ((r R) (s Bool) (d Bool) (a Bool) (g Bool)) R
  (make (val r) s d a g (octets r) (origin r) (text r)))
(define-fun num ((v Int)) R (mk v true true true true))
(define-fun invalid () R (mk 0 false false false true))
(define-fun truth ((x R)) Bool (= 1 (val x)))
(define-fun holds ((x R)) Bool (and (safe x) (truth x)))
(define-fun inRange ((v Int) (m Int)) Bool
  (and (<= (ite (or (= m 127) (= m 32767) (= m 2147483647) (= m 9223372036854775807)) (- (- m) 1) 0) v) (<= v m)))
(define-fun inside ((x R) (m Int)) Bool (and (safe x) (inRange (val x) m)))
(define-fun unpack ((x R)) R (num (div (val x) 2)))
(define-fun first ((x R)) Bool (= (mod (val x) 2) 0))
(define-fun within ((x R) (a Int) (b Int)) Bool
  (ite (= b 0) (inside x a) (ite (= b 4) (safe x) (and (safe x) (inside (unpack x) (ite (first x) a b))))))
(define-fun pack ((tag Int) (m Int) (x R)) R
  (mk (+ (* (val x) 2) tag) (inside x m) true true (given x)))
(define-fun inspect ((input R) (a R) (b R)) R
  (let ((r (ite (first input) a b))) (keep r (and (safe input) (safe r)) true true (and (given input) (given r)))))
(define-fun finish ((domain Bool) (p R) (body R) (post R)) R
  (keep body (and domain (holds p) (safe body) (holds post))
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
  (let ((r (ite (truth p) x y))) (keep r (and (safe p) (safe r)) true true (facts p r))))
(define-fun radix () Int 100000000000000000000)
(define-fun scalars ((x Int)) Int (div (div x radix) 10))
(define-fun firstWidth ((x Int)) Int (mod (div x radix) 10))
(define-fun validText ((x Int)) Bool
  (let ((n (scalars x)) (b (mod x radix)) (w (firstWidth x)))
    (or (= x 0)
        (and (> n 0) (<= 1 w) (<= w 4) (<= b 18446744073709551615)
             (<= (- n 1) (- b w)) (<= (- b w) (* 4 (- n 1)))))))
(define-fun label ((x Int) (id Int)) R
  (make (scalars x) true true true true (mod x radix) (+ (* 10 id) (firstWidth x)) emptyText))
(define-fun-rec utf8 ((s (Seq Int))) Int
  (ite (= (seq.len s) 0) 0
    (let ((c (seq.nth s 0)))
      (+ (ite (< c 128) 1 (ite (< c 2048) 2 (ite (< c 65536) 3 4)))
         (utf8 (seq.extract s 1 (- (seq.len s) 1)))))))
(define-fun literal ((s (Seq Int))) R (make (seq.len s) true true true true (utf8 s) 0 s))
(define-fun b258 ((x R)) R (mk (val x) (safe x) true true (given x)))
(define-fun b259 ((x R)) R (mk (octets x) (safe x) true true (given x)))
(declare-fun sliceBytes (Int Int Int) Int)
(declare-fun sliceId (Int Int Int) Int)
(define-fun b260 ((x R) (a R) (k R)) R
  (let ((i (val a)) (n (val k)) (id (origin x)) (rest (- (val x) (val k))))
    (let ((b (sliceBytes id i n)) (s (seq.extract (text x) i n))
          (ok (and (safe x) (both a k) (<= 0 i) (<= 0 n) (<= (+ i n) (val x))))
          (lo (- (octets x) (* 4 rest))) (hi (- (octets x) rest)))
      (make n ok true true (and (given x) (facts a k))
        (ite (= id 0) (utf8 s)
          (ite (and (> id 0) (= i 0) (= n 1)) (mod id 10)
            (ite (and (<= n b) (<= b (* 4 n)) (<= lo b) (<= b hi)) b (ite (> lo n) lo n))))
        (ite (= id 0) 0 (- (- 1) (abs (sliceId id i n)))) s))))
(define-fun b261 ((x R) (y R)) R (pred (= (text x) (text y)) (both x y) (facts x y)))
(define-fun b262 ((x R) (y R)) R (b33 (b261 x y)))
(define-fun b263 ((x R) (y R)) R (literal (seq.++ (text x) (text y))))
(define-fun b15677 ((x R) (y R)) R (pred (= (val x) (val y)) (both x y) (facts x y)))
(define-fun b8509 ((x R) (y R)) R (pred (distinct (val x) (val y)) (both x y) (facts x y)))
(define-fun b60 ((x R) (y R)) R (pred (< (val x) (val y)) (both x y) (facts x y)))
(define-fun b62 ((x R) (y R)) R (pred (> (val x) (val y)) (both x y) (facts x y)))
(define-fun reading ((x R)) Float32 ((_ to_fp 8 24) ((_ int2bv 32) (val x))))
(define-fun b266 ((x R)) R
  (pred (not (or (fp.isInfinite (reading x)) (fp.isNaN (reading x)))) (safe x) (given x)))
(define-fun b267 ((x R) (y R)) R
  (let ((s (fp.add RNE (reading x) (reading y))))
    (mk (bv2int (ite (fp.isNaN s) #x7fc00000 (fp.to_ieee_bv s))) (both x y) true true (facts x y))))
(define-fun b268 ((x R) (y R)) R (pred (fp.gt (reading x) (reading y)) (both x y) (facts x y)))
(define-fun doubleReading ((x R)) Float64 ((_ to_fp 11 53) ((_ int2bv 64) (val x))))
(define-fun b270 ((x R)) R
  (pred (not (or (fp.isInfinite (doubleReading x)) (fp.isNaN (doubleReading x)))) (safe x) (given x)))
(define-fun b271 ((x R) (y R)) R
  (let ((s (fp.add RNE (doubleReading x) (doubleReading y))))
    (mk (bv2int (ite (fp.isNaN s) #x7ff8000000000000 (fp.to_ieee_bv s))) (both x y) true true (facts x y))))
(define-fun b272 ((x R) (y R)) R (pred (fp.gt (doubleReading x) (doubleReading y)) (both x y) (facts x y)))
(define-fun b273 ((x R)) R
  (let ((v ((_ to_fp 11 53) RNE (reading x))))
    (mk (bv2int (ite (fp.isNaN v) #x7ff8000000000000 (fp.to_ieee_bv v))) (safe x) true true (given x))))
(define-fun b274 ((x R)) R
  (let ((v ((_ to_fp 8 24) RNE (doubleReading x))))
    (mk (bv2int (ite (fp.isNaN v) #x7fc00000 (fp.to_ieee_bv v)))
        (and (safe x) (or (fp.isInfinite (doubleReading x)) (not (fp.isInfinite v)))) true true (given x))))
(define-fun b275 ((x R)) R
  (mk (bv2int (fp.to_ieee_bv ((_ to_fp 8 24) RNE ((_ int2bv 65) (val x))))) (safe x) true true (given x)))
(define-fun b276 ((x R)) R
  (mk (bv2int (fp.to_ieee_bv ((_ to_fp 11 53) RNE ((_ int2bv 65) (val x))))) (safe x) true true (given x)))
(define-fun truncateReading ((m Int) (x R) (v Float64)) R
  (let ((lo (ite (inRange (- 1) m) (- (- m) 2) (- 1)))
        (mag (bv2int ((_ fp.to_ubv 64) RTZ (fp.abs v)))))
    (mk (ite (fp.isNegative v) (- mag) mag)
        (and (safe x) (fp.gt v ((_ to_fp 11 53) RTN (to_real lo)))
             (fp.lt v ((_ to_fp 11 53) RNE (to_real (+ m 1))))) true true (given x))))
(define-fun b277 ((m Int) (x R)) R (truncateReading m x ((_ to_fp 11 53) RNE (reading x))))
(define-fun b278 ((m Int) (x R)) R (truncateReading m x (doubleReading x)))
(define-fun b15421 ((x R) (y R)) R (pred (<= (val x) (val y)) (both x y) (facts x y)))
(define-fun b15933 ((x R) (y R)) R (pred (>= (val x) (val y)) (both x y) (facts x y)))
(define-fun checked ((m Int) (v Int) (ok Bool) (assumptions Bool)) R
  (mk v (and ok (or (= m 0) (inRange v m))) true true assumptions))
(define-fun narrow ((m Int) (x R)) R (checked m (val x) (safe x) (given x)))
(define-fun b43 ((m Int) (x R) (y R)) R (checked m (+ (val x) (val y)) (both x y) (facts x y)))
(define-fun b45 ((m Int) (x R) (y R)) R (checked m (- (val x) (val y)) (both x y) (facts x y)))
(define-fun b42 ((m Int) (x R) (y R)) R (checked m (* (val x) (val y)) (both x y) (facts x y)))
(define-fun quot ((x Int) (y Int)) Int
  (let ((q (div (abs x) (abs y)))) (ite (= (< x 0) (< y 0)) q (- q))))
(define-fun b47 ((m Int) (x R) (y R)) R
  (checked m (quot (val x) (val y)) (and (both x y) (distinct 0 (val y))) (facts x y)))
(define-fun b37 ((m Int) (x R) (y R)) R
  (checked m (- (val x) (* (val y) (quot (val x) (val y)))) (and (both x y) (distinct 0 (val y))) (facts x y)))
