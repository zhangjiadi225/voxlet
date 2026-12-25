use super::MediaResult;
use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
    str::FromStr,
};
use voxlet_compiler::pipelines::video::VideoAdapterSpec;

/// Parse once in sequence so --adapter-arg can itself be a flag.
#[derive(Default)]
pub struct Options<'a>(BTreeMap<&'a str, Vec<&'a str>>);

impl<'a> Options<'a> {
    pub fn parse(args: &'a [String]) -> MediaResult<Self> {
        let mut opts = Self::default();
        let mut iter = args.iter().map(String::as_str);
        while let Some(key) = iter.next() {
            if !key.starts_with("--") {
                return Err(format!("unexpected argument {key}").into());
            }
            let value = match key {
                "--all-tracks" | "--json" | "--source-ref" | "--dense-particles" | "--key-bg" => {
                    "true"
                }
                _ => iter
                    .next()
                    .ok_or_else(|| format!("missing value for {key}"))?,
            };
            opts.0.entry(key).or_default().push(value);
        }
        Ok(opts)
    }

    pub fn one(&mut self, key: &str) -> MediaResult<Option<&'a str>> {
        match self.0.remove(key).as_deref() {
            None => Ok(None),
            Some([v]) => Ok(Some(*v)),
            _ => Err(format!("duplicate {key}").into()),
        }
    }

    pub fn many(&mut self, key: &str) -> Vec<String> {
        self.0
            .remove(key)
            .unwrap_or_default()
            .into_iter()
            .map(String::from)
            .collect()
    }

    pub fn path(&mut self, key: &str) -> MediaResult<&'a Path> {
        Ok(Path::new(
            self.one(key)?.ok_or_else(|| format!("{key} is required"))?,
        ))
    }

    pub fn number<T: FromStr>(&mut self, key: &str) -> MediaResult<Option<T>> {
        Ok(self
            .one(key)?
            .map(|v| v.parse().map_err(|_| format!("invalid {key} value '{v}'")))
            .transpose()?)
    }

    pub fn program(&mut self, id: &str) -> MediaResult<Option<VideoAdapterSpec>> {
        let args = self.many("--adapter-arg");
        match self.one("--adapter-bin")? {
            Some(program) => Ok(Some(VideoAdapterSpec {
                id: id.into(),
                program: PathBuf::from(program),
                args,
            })),
            None if args.is_empty() => Ok(None),
            None => Err("--adapter-arg requires --adapter-bin".into()),
        }
    }

    pub fn finish(self) -> MediaResult<()> {
        if let Some(key) = self.0.keys().next() {
            return Err(format!("unknown option {key}").into());
        }
        Ok(())
    }
}

pub fn range(value: &str) -> MediaResult<Range<u32>> {
    let (a, b) = value.split_once(':').ok_or("expected start:end")?;
    let range = a.parse()?..b.parse()?;
    if range.is_empty() {
        return Err("empty frame range".into());
    }
    Ok(range)
}
