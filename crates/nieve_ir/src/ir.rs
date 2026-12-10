//! Stage 2: HIR lowered to a control-flow graph of typed locals.
//!
//! Error edges and suspension points are first-class. Closures are records.
//! This stage does not emit FuseVM ops.

use std::fmt::{self, Write};

use nieve_base::Name;
use smol_str::SmolStr;

use crate::hir::{HirExpr, HirExprKind, HirFunction, HirLiteral, HirStmt};

/// One callable as Nieve IR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrFunction {
    pub name: Name,
    pub signature: String,
    pub parameters: Vec<Name>,
    pub blocks: Vec<IrBlock>,
}

/// A group of functions (for dumps of several callables from one file).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct IrModule {
    pub functions: Vec<IrFunction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrBlock {
    pub id: u32,
    pub params: Vec<IrLocal>,
    pub ops: Vec<IrOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrLocal {
    pub name: Name,
    pub ty: SmolStr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IrOp {
    Literal {
        dest: Name,
        value: HirLiteral,
    },
    Move {
        dest: Name,
        src: Name,
    },
    Call {
        dest: Option<Name>,
        target: String,
        args: Vec<Name>,
        /// Normal successor; `None` means the result stays in `dest`.
        ok: Option<u32>,
        /// Error edge; `None` means the call cannot throw in this slice.
        err: Option<u32>,
    },
    Branch {
        cond: Name,
        then_block: u32,
        else_block: u32,
    },
    Jump {
        block: u32,
        args: Vec<Name>,
    },
    Return {
        value: Option<Name>,
    },
    /// Record / closure value: destination gets a record of named fields.
    Record {
        dest: Name,
        fields: Vec<(Name, Name)>,
    },
    Unsupported(SmolStr),
}

/// Lower one HIR function to a small CFG. Control forms become blocks; calls
/// get an ok edge (and an err edge placeholder when effects mention `throws`).
pub fn lower_function(hir: &HirFunction) -> IrFunction {
    let mut builder = Builder::new();
    let entry = builder.new_block(Vec::new());
    builder.current = entry;
    let value = builder.expr(&hir.body);
    builder.push(IrOp::Return { value });
    IrFunction {
        name: hir.name,
        signature: hir.signature.clone(),
        parameters: hir.parameters.iter().filter_map(|p| p.name).collect(),
        blocks: builder.blocks,
    }
}

struct Builder {
    blocks: Vec<IrBlock>,
    current: u32,
    next_temp: u32,
}

impl Builder {
    fn new() -> Self {
        Self {
            blocks: Vec::new(),
            current: 0,
            next_temp: 0,
        }
    }

    fn new_block(&mut self, params: Vec<IrLocal>) -> u32 {
        let id = self.blocks.len() as u32;
        self.blocks.push(IrBlock {
            id,
            params,
            ops: Vec::new(),
        });
        id
    }

    fn push(&mut self, op: IrOp) {
        self.blocks[self.current as usize].ops.push(op);
    }

    fn temp(&mut self, hint: &str) -> Name {
        let index = self.next_temp;
        self.next_temp += 1;
        let label = format!("%{hint}{index}");
        Name::new(&label)
    }

    fn expr(&mut self, expr: &HirExpr) -> Option<Name> {
        match &expr.kind {
            HirExprKind::Literal(lit) => {
                let dest = self.temp("lit");
                self.push(IrOp::Literal {
                    dest,
                    value: lit.clone(),
                });
                Some(dest)
            }
            HirExprKind::Local(name) => Some(*name),
            HirExprKind::Block { statements, tail } => {
                for stmt in statements {
                    self.stmt(stmt);
                }
                match tail {
                    Some(tail) => self.expr(tail),
                    None => {
                        let dest = self.temp("unit");
                        self.push(IrOp::Literal {
                            dest,
                            value: HirLiteral::Unit,
                        });
                        Some(dest)
                    }
                }
            }
            HirExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let cond = self.expr(condition).unwrap_or_else(|| self.temp("cond"));
                let then_b = self.new_block(Vec::new());
                let else_b = self.new_block(Vec::new());
                let phi = Name::new("%phi");
                let join = self.new_block(vec![IrLocal {
                    name: phi,
                    ty: SmolStr::new_static("any"),
                }]);
                self.push(IrOp::Branch {
                    cond,
                    then_block: then_b,
                    else_block: else_b,
                });
                self.current = then_b;
                let then_v = self.expr(then_branch).unwrap_or_else(|| self.temp("then"));
                self.push(IrOp::Jump {
                    block: join,
                    args: vec![then_v],
                });
                self.current = else_b;
                let else_v = match else_branch {
                    Some(branch) => self.expr(branch).unwrap_or_else(|| self.temp("else")),
                    None => {
                        let dest = self.temp("unit");
                        self.push(IrOp::Literal {
                            dest,
                            value: HirLiteral::Unit,
                        });
                        dest
                    }
                };
                self.push(IrOp::Jump {
                    block: join,
                    args: vec![else_v],
                });
                self.current = join;
                Some(phi)
            }
            HirExprKind::Call {
                target,
                arguments,
                effects,
            } => {
                let args: Vec<_> = arguments
                    .iter()
                    .filter_map(|argument| self.expr(argument))
                    .collect();
                let dest = self.temp("call");
                let throws = effects.iter().any(|effect| effect.starts_with("throws"));
                let (ok, err) = if throws {
                    let ok_name = Name::new("%ok");
                    let err_name = Name::new("%err");
                    let ok = self.new_block(vec![IrLocal {
                        name: ok_name,
                        ty: SmolStr::new_static("any"),
                    }]);
                    let err = self.new_block(vec![IrLocal {
                        name: err_name,
                        ty: SmolStr::new_static("any"),
                    }]);
                    let resume = self.current;
                    self.current = err;
                    self.push(IrOp::Return {
                        value: Some(err_name),
                    });
                    self.current = resume;
                    (Some(ok), Some(err))
                } else {
                    (None, None)
                };
                self.push(IrOp::Call {
                    dest: Some(dest),
                    target: target.clone(),
                    args,
                    ok,
                    err,
                });
                if let Some(ok) = ok {
                    self.current = ok;
                    Some(Name::new("%ok"))
                } else {
                    Some(dest)
                }
            }
            HirExprKind::Field { base, name } => {
                let base = self.expr(base).unwrap_or_else(|| self.temp("base"));
                let dest = self.temp("field");
                self.push(IrOp::Call {
                    dest: Some(dest),
                    target: format!("field {}", name.as_str()),
                    args: vec![base],
                    ok: None,
                    err: None,
                });
                Some(dest)
            }
            HirExprKind::Unsupported(reason) => {
                self.push(IrOp::Unsupported(reason.clone()));
                None
            }
        }
    }

    fn stmt(&mut self, stmt: &HirStmt) {
        match stmt {
            HirStmt::Bind { name, value, .. } => {
                if let Some(src) = self.expr(value)
                    && src != *name
                {
                    self.push(IrOp::Move { dest: *name, src });
                }
            }
            HirStmt::Assign { name, value } => {
                if let Some(src) = self.expr(value) {
                    self.push(IrOp::Move { dest: *name, src });
                }
            }
            HirStmt::Evaluate(value) => {
                let _ = self.expr(value);
            }
            HirStmt::For {
                name,
                iterable,
                body,
            } => {
                let iter = self.expr(iterable).unwrap_or_else(|| self.temp("iter"));
                self.push(IrOp::Unsupported(SmolStr::new(format!(
                    "for {} in {}",
                    name.as_str(),
                    iter.as_str()
                ))));
                let _ = self.expr(body);
            }
            HirStmt::Unsupported(reason) => {
                self.push(IrOp::Unsupported(reason.clone()));
            }
        }
    }
}

/// Textual dump for snapshot tests.
pub fn dump_ir(function: &IrFunction) -> String {
    let mut out = String::new();
    let params: Vec<_> = function
        .parameters
        .iter()
        .map(|name| name.as_str().to_owned())
        .collect();
    let _ = writeln!(
        out,
        "fn {} ({}) {}",
        function.name.as_str(),
        params.join(", "),
        function.signature
    );
    for block in &function.blocks {
        let params: Vec<_> = block
            .params
            .iter()
            .map(|local| format!("{}: {}", local.name.as_str(), local.ty))
            .collect();
        if params.is_empty() {
            let _ = writeln!(out, "bb{}:", block.id);
        } else {
            let _ = writeln!(out, "bb{}({}):", block.id, params.join(", "));
        }
        for op in &block.ops {
            dump_op(&mut out, op);
        }
    }
    out
}

fn dump_op(out: &mut String, op: &IrOp) {
    match op {
        IrOp::Literal { dest, value } => {
            let _ = writeln!(out, "  {} = {:?}", dest.as_str(), value);
        }
        IrOp::Move { dest, src } => {
            let _ = writeln!(out, "  {} = {}", dest.as_str(), src.as_str());
        }
        IrOp::Call {
            dest,
            target,
            args,
            ok,
            err,
        } => {
            let dest = dest
                .map(|name| format!("{} = ", name.as_str()))
                .unwrap_or_default();
            let args: Vec<_> = args.iter().map(|a| a.as_str().to_owned()).collect();
            let mut edges = String::new();
            if let Some(ok) = ok {
                edges.push_str(&format!(" -> ok bb{ok}"));
            }
            if let Some(err) = err {
                edges.push_str(&format!(", err bb{err}"));
            }
            let _ = writeln!(out, "  {dest}call {target}({}){edges}", args.join(", "));
        }
        IrOp::Branch {
            cond,
            then_block,
            else_block,
        } => {
            let _ = writeln!(
                out,
                "  branch {} -> bb{}, bb{}",
                cond.as_str(),
                then_block,
                else_block
            );
        }
        IrOp::Jump { block, args } => {
            let args: Vec<_> = args.iter().map(|a| a.as_str().to_owned()).collect();
            let _ = writeln!(out, "  jump bb{}({})", block, args.join(", "));
        }
        IrOp::Return { value } => match value {
            Some(name) => {
                let _ = writeln!(out, "  return {}", name.as_str());
            }
            None => {
                let _ = writeln!(out, "  return");
            }
        },
        IrOp::Record { dest, fields } => {
            let fields: Vec<_> = fields
                .iter()
                .map(|(name, value)| format!("{}: {}", name.as_str(), value.as_str()))
                .collect();
            let _ = writeln!(
                out,
                "  {} = record {{ {} }}",
                dest.as_str(),
                fields.join(", ")
            );
        }
        IrOp::Unsupported(reason) => {
            let _ = writeln!(out, "  unsupported {reason}");
        }
    }
}

impl fmt::Display for IrFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&dump_ir(self))
    }
}
