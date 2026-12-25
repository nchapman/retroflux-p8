use super::{Output, Program, Value, Vm, run};

fn output(source: &[u8]) -> Vec<Vec<Value>> {
    run(&Program::compile(source).unwrap()).0
}

#[test]
fn string_library_preserves_nul_and_high_bytes() {
    let rows = output(
        br#"local s=string.char(65,0,255,122)
            printh(string.len(s),string.byte(s),string.byte(s,-3,9))
            printh(string.lower(s),string.upper(s),string.reverse(s))
            printh(string.rep('ab',2),string.rep(3,3,':'),string.rep('x',-1))
            printh(string.byte(s,3,2))"#,
    );
    assert_eq!(rows[0], [4, 65, 0, 255, 122].map(Value::int));
    assert_eq!(
        rows[1],
        [b"a\0\xffz", b"A\0\xffZ", b"z\xff\0A"].map(|s| Value::string(s.to_vec()))
    );
    assert_eq!(rows[2], ["abab", "3:3:3", ""].map(Value::name));
    assert!(rows[3].is_empty());
}

#[test]
fn conversions_distinguish_guest_types_and_handle_strings() {
    let rows = output(
        br#"local t={}
            printh(type(true),type(1),type(''),type(printh))
            printh(tostr(false),tostr('hi'),tostring(nil),tostr(printh,true))
            assert(tostr(t,1)==tostring(t))
            printh(tostr(t),sub(tostring(t),1,9))
            printh(tonum(4),tonum(' +65536px',2),'12'+'x')
            printh('10'<'2','10'>2,'2'<=2,'10'>='2')"#,
    );
    assert_eq!(
        rows[0],
        ["boolean", "number", "string", "function"].map(Value::name)
    );
    assert_eq!(
        rows[1],
        ["false", "hi", "nil", "function: printh"].map(Value::name)
    );
    assert_eq!(rows[2], ["[table]", "table: 0x"].map(Value::name));
    assert_eq!(rows[3], [4, 1, 12].map(Value::int));
    assert_eq!(rows[4], [true, true, true, false].map(Value::Bool));
}

#[test]
fn callable_table_forwards_varargs_and_writes_back_inherited_values() {
    let rows = output(
        br#"local defaults={score=10}
            local t=setmetatable({}, {__index=defaults, __call=function(self,key,...)
                self[key]+=...
                return self[key],select('#',...),select(-2,...)
            end})
            total,counted,blank,last=t('score',4,nil,'ok')
            printh(total,counted,blank,last)
            printh(defaults.score,rawget(t,'score'))"#,
    );
    assert_eq!(
        rows[0],
        [Value::int(14), Value::int(3), Value::Nil, Value::name("ok")]
    );
    assert_eq!(rows[1], [10, 14].map(Value::int));
}

#[test]
fn binary_metamethods_prefer_the_left_operand_and_keep_argument_order() {
    let rows = output(
        br#"local a=setmetatable({n=8},{__sub=function(x,y) return x.n-y.n end})
            local b=setmetatable({n=3},{
                __sub=function() return 99 end,
                __div=function(x,y) return x/y.n end,
                __mod=function(x,y) return x%y.n end,
                __pow=function(x,y) return x^y.n end,
                __concat=function(x,y) return x..y.n end})
            printh(a-b,12/b,8%b,2^b)
            printh('n='..b)"#,
    );
    assert_eq!(rows[0], [5, 4, 2, 8].map(Value::int));
    assert_eq!(rows[1], [Value::name("n=3")]);
}

#[test]
fn coroutine_rejects_running_and_dead_resumes_without_changing_status() {
    let rows = output(
        br#"local co
            co=coroutine.create(function()
                printh(coroutine.status(co),coresume(co))
                return costatus(co)
            end)
            printh(costatus(co),coresume(co))
            printh(costatus(co),coroutine.resume(co))
            printh(costatus(co),''..co..{}..printh)"#,
    );
    let rejected = |state| {
        [
            Value::name(state),
            Value::Bool(false),
            Value::name("cannot resume coroutine"),
        ]
    };
    assert_eq!(rows[0], rejected("running"));
    assert_eq!(
        rows[1],
        [
            Value::name("suspended"),
            Value::Bool(true),
            Value::name("running")
        ]
    );
    assert_eq!(rows[2], rejected("dead"));
    assert_eq!(
        rows[3],
        ["dead", "[thread][table][function]"].map(Value::name)
    );
}

#[test]
fn missing_values_return_no_results_rather_than_one_nil() {
    let rows = output(
        br#"local t={1}
            printh(select('#',split(nil)),select('#',type()),select('#',tonum({})))
            printh(select('#',count(nil)),select('#',deli({})),select('#',del(t,2)),#t)"#,
    );
    assert_eq!(rows[0], [0, 0, 0].map(Value::int));
    assert_eq!(rows[1], [0, 0, 0, 1].map(Value::int));
}

#[test]
fn pairs_pads_extra_loop_variables_with_nil() {
    let rows = output(b"for k,v,extra in pairs({x=7}) do printh(k,v,extra) end");
    assert_eq!(rows, [[Value::name("x"), Value::int(7), Value::Nil]]);
}

#[test]
fn invalid_calls_and_excessive_expansions_report_guest_errors() {
    for (source, message) in [
        ("string.char(256)", "byte out of range"),
        ("string.len(false)", "string expected"),
        (
            "local s=string.rep('ab',16384) string.byte(s,1,-1)",
            "too many string results",
        ),
        (
            "local s=string.rep(string.rep('x',32),20000) select(1,s,s)",
            "string too large",
        ),
        (
            "select(1,nil,unpack({},1,32767))",
            "too many select results",
        ),
        ("unpack({},0,32767)", "too many results"),
        ("inext(1)", "expected table for inext"),
        ("for k in next,1 do end", "expected table for next"),
        ("rawget(1,1)", "expected table"),
        ("cocreate(1)", "expected coroutine function"),
        ("costatus(1)", "expected thread"),
        ("coresume(1)", "expected coroutine"),
        ("local t={} t()", "table is not callable"),
        ("local f=false f()", "attempt to call false"),
    ] {
        let program = Program::compile(source.as_bytes()).unwrap();
        let mut vm = Vm::new();
        vm.install().unwrap();
        let error = vm.run(&program, &mut Output::default()).unwrap_err();
        assert!(error.ends_with(message), "{source}: {error}");
    }
}
