Search := [].{
    finish : { epoch : U64, active : Bool }, U64 -> { epoch : U64, active : Bool, accepted : Bool }
    finish = |state, ticket| {
        accepted = state.active and ticket == state.epoch
        { epoch: state.epoch, active: state.active and ticket != state.epoch, accepted }
    }
}

expect Search.finish({ epoch: 2, active: True }, 2) == { epoch: 2, active: False, accepted: True }
expect Search.finish({ epoch: 2, active: True }, 1) == { epoch: 2, active: True, accepted: False }
expect Search.finish({ epoch: 2, active: False }, 2) == { epoch: 2, active: False, accepted: False }
expect Search.finish({ epoch: 18446744073709551615, active: True }, 0) == { epoch: 18446744073709551615, active: True, accepted: False }
