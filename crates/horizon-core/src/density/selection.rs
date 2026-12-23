use super::*;

#[derive(Clone, Debug)]
pub struct RangeChoiceSampler {
    pub input: Arc<dyn DensitySampler>,
    pub min_inclusive: f32,
    pub max_exclusive: f32,
    pub when_in_range: Arc<dyn DensitySampler>,
    pub when_out_of_range: Arc<dyn DensitySampler>,
}
impl RangeChoiceSampler {
    fn contains(&self, value: f32) -> bool {
        value >= self.min_inclusive && value < self.max_exclusive
    }
}
impl DensitySampler for RangeChoiceSampler {
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        if self.contains(self.input.sample_value(context, position)?) {
            self.when_in_range.sample_value(context, position)
        } else {
            self.when_out_of_range.sample_value(context, position)
        }
    }
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_exact_buffer(buffer, volume)?;
        context.with_buffer(volume.size(), |context, input| {
            self.input.sample_volume(context, input, volume)?;
            let inside = self.contains(input[0]);
            let (first, other) = if inside {
                (&self.when_in_range, &self.when_out_of_range)
            } else {
                (&self.when_out_of_range, &self.when_in_range)
            };
            first.sample_volume(context, buffer, volume)?;
            if input.iter().all(|&value| self.contains(value) == inside) {
                return Ok(());
            }
            context.with_buffer(volume.size(), |context, scratch| {
                other.sample_volume(context, scratch, volume)?;
                for i in 0..buffer.len() {
                    if self.contains(input[i]) != inside {
                        buffer[i] = scratch[i];
                    }
                }
                Ok(())
            })
        })
    }
}

/// An explicitly compiled value. Distinguishing literal constants here avoids
/// scratch allocation in the constant-endpoint interpolation specializations.
#[derive(Clone, Debug)]
pub enum DensityValue {
    Constant(f32),
    Sampler(Arc<dyn DensitySampler>),
}
impl DensityValue {
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        match self {
            Self::Constant(value) => Ok(*value),
            Self::Sampler(sampler) => sampler.sample_value(context, position),
        }
    }
    fn with_volume<T>(
        &self,
        context: &mut SamplerContext,
        volume: DensityVolume,
        use_values: impl FnOnce(&mut SamplerContext, Values<'_>) -> Result<T, SampleError>,
    ) -> Result<T, SampleError> {
        match self {
            Self::Constant(value) => use_values(context, Values::Constant(*value)),
            Self::Sampler(sampler) => context.with_buffer(volume.size(), |context, buffer| {
                sampler.sample_volume(context, buffer, volume)?;
                use_values(context, Values::Buffer(buffer))
            }),
        }
    }
}
#[derive(Clone, Copy)]
enum Values<'a> {
    Constant(f32),
    Buffer(&'a [f32]),
}
impl Values<'_> {
    fn get(self, index: usize) -> f32 {
        match self {
            Self::Constant(value) => value,
            Self::Buffer(buffer) => buffer[index],
        }
    }
}
#[derive(Clone, Debug)]
pub struct LerpSampler {
    pub alpha: Arc<dyn DensitySampler>,
    pub first: DensityValue,
    pub second: DensityValue,
}
fn interpolate(alpha: f32, first: f32, second: f32) -> f32 {
    if alpha == 0.0 {
        first
    } else if alpha == 1.0 {
        second
    } else {
        first + alpha * (second - first)
    }
}
impl DensitySampler for LerpSampler {
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        let alpha = self.alpha.sample_value(context, position)?;
        if alpha == 0.0 {
            return self.first.sample_value(context, position);
        }
        if alpha == 1.0 {
            return self.second.sample_value(context, position);
        }
        let first = self.first.sample_value(context, position)?;
        let second = self.second.sample_value(context, position)?;
        Ok(interpolate(alpha, first, second))
    }
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_exact_buffer(buffer, volume)?;
        self.alpha.sample_volume(context, buffer, volume)?;
        self.first.with_volume(context, volume, |context, first| {
            self.second.with_volume(context, volume, |_, second| {
                for (index, alpha) in buffer.iter_mut().enumerate() {
                    *alpha = interpolate(*alpha, first.get(index), second.get(index));
                }
                Ok(())
            })
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidIntervals;
impl std::fmt::Display for InvalidIntervals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("compiled interval selection requires one more branch than thresholds, at most 256 branches")
    }
}
impl std::error::Error for InvalidIntervals {}

/// Compiled interval selection. Threshold order is preserved, including NaNs
/// and equal thresholds; sorting and codec validation belong to the compiler.
/// `single_threshold` selects vanilla's one-threshold sampler, whose bulk
/// path samples the other branch into one scratch buffer before copying any
/// differing cells; the multi-threshold sampler instead samples each other
/// branch lazily at its first differing cell and copies as it goes.
#[derive(Clone, Debug)]
pub struct IntervalSelectSampler {
    input: Arc<dyn DensitySampler>,
    thresholds: Vec<f32>,
    branches: Vec<Arc<dyn DensitySampler>>,
    single_threshold: bool,
}
impl IntervalSelectSampler {
    pub fn new(
        input: Arc<dyn DensitySampler>,
        thresholds: Vec<f32>,
        branches: Vec<Arc<dyn DensitySampler>>,
    ) -> Result<Self, InvalidIntervals> {
        if branches.len() > 256 || thresholds.len().checked_add(1) != Some(branches.len()) {
            return Err(InvalidIntervals);
        }
        Ok(Self {
            input,
            thresholds,
            branches,
            single_threshold: false,
        })
    }
    /// Vanilla's `SingleThresholdSampler`: one threshold, an if-below branch
    /// (index 0) and an if-above branch (index 1).
    pub fn new_single_threshold(
        input: Arc<dyn DensitySampler>,
        threshold: f32,
        if_below: Arc<dyn DensitySampler>,
        if_above: Arc<dyn DensitySampler>,
    ) -> Self {
        Self {
            input,
            thresholds: vec![threshold],
            branches: vec![if_below, if_above],
            single_threshold: true,
        }
    }
    fn select(&self, value: f32) -> usize {
        self.thresholds
            .iter()
            .position(|threshold| value < *threshold)
            .unwrap_or(self.branches.len() - 1)
    }
}
impl DensitySampler for IntervalSelectSampler {
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        let value = self.input.sample_value(context, position)?;
        self.branches[self.select(value)].sample_value(context, position)
    }
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_exact_buffer(buffer, volume)?;
        let volume_size = volume.size();
        context.with_buffer(volume_size, |context, input| {
            self.input.sample_volume(context, input, volume)?;
            let first = self.select(input[0]);
            self.branches[first].sample_volume(context, buffer, volume)?;
            let first_diff = (1..volume_size)
                .find(|&index| self.select(input[index]) != first)
                .unwrap_or(volume_size);
            if first_diff == volume_size {
                return Ok(());
            }
            if self.single_threshold {
                let other = 1 - first;
                return context.with_buffer(volume_size, |context, scratch| {
                    self.branches[other].sample_volume(context, scratch, volume)?;
                    for index in first_diff..volume_size {
                        if self.select(input[index]) != first {
                            buffer[index] = scratch[index];
                        }
                    }
                    Ok(())
                });
            }
            let others = self.branches.len() - 1;
            let total = volume_size
                .checked_mul(others)
                .filter(|count| *count <= isize::MAX as usize / size_of::<f32>())
                .ok_or(DensityError::VolumeTooLarge)?;
            context.with_buffer(total, |context, values| {
                let mut sampled = vec![false; self.branches.len()];
                for index in first_diff..volume_size {
                    let selected = self.select(input[index]);
                    if selected == first {
                        continue;
                    }
                    let slot = if selected < first {
                        selected
                    } else {
                        selected - 1
                    };
                    if !sampled[selected] {
                        sampled[selected] = true;
                        let chunk = &mut values[slot * volume_size..(slot + 1) * volume_size];
                        self.branches[selected].sample_volume(context, chunk, volume)?;
                    }
                    buffer[index] = values[slot * volume_size + index];
                }
                Ok(())
            })
        })
    }
}
